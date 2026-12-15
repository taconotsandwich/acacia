use std::collections::HashSet;

use acacia_core::Entity;
use acacia_ecs::world::World;
use acacia_ecs::{Component, hierarchy::Parent};

use crate::error_buffer::{report, set_last_error};
use crate::ffi::{
    access,
    batch::{each_status, write_result},
};
use crate::script_commands::{self, CoreCommand};
use crate::status::StatusCode;
use crate::types::FfiEntity;
use acacia_ffi_abi::{ArgError, Out, out_slice, query_out_slice, slice};

/// Upper bound on the ancestor walk. The chain is normally a handful of nodes;
/// this only exists so a transient overlay-induced cycle or a pathologically
/// deep hierarchy stops the overlay recompute instead of looping forever. It is
/// generous relative to any real scene hierarchy.
const MAX_ANCESTOR_WALK: usize = 4096;

/// Shared dimension-parameterized contract for local/global transform FFI and
/// same-frame read-through overlay resolution.
pub(super) trait TransformOverlayOps: Sized {
    type Local: Component + Copy;
    type Global: Component + Copy;
    type Pending;
    type FfiTransform: Copy;

    const MISSING_LOCAL: &'static str;
    const MISSING_GLOBAL: &'static str;
    const DIMENSION: u8;

    fn overlay_or_parent_empty() -> bool;
    fn overlay_get(entity: Entity) -> Option<Self::Pending>;
    fn apply_pending(local: &mut Self::Local, pending: &Self::Pending);
    fn global_identity() -> Self::Global;
    fn combine_global_local(parent: &Self::Global, local: &Self::Local) -> Self::Global;
    fn local_identity() -> Self::Local;
    fn local_to_ffi(local: Self::Local) -> Self::FfiTransform;
    fn global_to_ffi(global: Self::Global) -> Self::FfiTransform;
    fn local_from_ffi(ffi: Self::FfiTransform) -> Self::Local;
    fn overlay_record_transform(entity: Entity, ffi: Self::FfiTransform);
    fn set_transform_command(entity: Entity, ffi: Self::FfiTransform) -> CoreCommand;
}

#[inline]
fn overlaid_parent<O: TransformOverlayOps>(world: &World, entity: Entity) -> Option<Entity> {
    script_commands::overlay_get_parent(entity)
        .unwrap_or_else(|| world.get_component::<Parent>(entity).map(|p| p.0))
        .filter(|&parent| {
            world.get_component::<O::Local>(parent).is_some()
                || world.get_component::<O::Global>(parent).is_some()
                || O::overlay_get(parent).is_some()
        })
}

#[inline]
fn entity_is_overlay_dirty<O: TransformOverlayOps>(entity: Entity) -> bool {
    O::overlay_get(entity).is_some() || script_commands::overlay_get_parent(entity).is_some()
}

#[inline]
fn overlaid_local<O: TransformOverlayOps>(world: &World, entity: Entity) -> O::Local {
    let mut local = world
        .get_component::<O::Local>(entity)
        .map(|value| *value)
        .unwrap_or_else(O::local_identity);
    if let Some(pending) = O::overlay_get(entity) {
        O::apply_pending(&mut local, &pending);
    }
    local
}

/// Read-through world transform reflecting this script's own and any ancestor's
/// same-frame pending transform/reparent writes, composed via
/// [`TransformOverlayOps::combine_global_local`].
///
/// Returns `None` when not in deferred mode, when neither `entity` nor any
/// ancestor is overlay-dirty, or when `entity` has no live global component.
pub(super) fn overlaid_global_transform<O: TransformOverlayOps>(world: &World, entity: Entity) -> Option<O::Global> {
    if !script_commands::is_deferred() || O::overlay_or_parent_empty() {
        return None;
    }
    let _ = world.get_component::<O::Global>(entity)?;

    let mut chain: Vec<Entity> = Vec::new();
    let mut visited: HashSet<Entity> = HashSet::new();
    let mut highest_dirty: Option<usize> = None;

    let mut cursor = Some(entity);
    while let Some(e) = cursor {
        if chain.len() >= MAX_ANCESTOR_WALK || !visited.insert(e) {
            return None;
        }
        if entity_is_overlay_dirty::<O>(e) {
            highest_dirty = Some(chain.len());
        }
        chain.push(e);
        cursor = overlaid_parent::<O>(world, e);
    }

    let highest_dirty = highest_dirty?;

    let base = match overlaid_parent::<O>(world, chain[highest_dirty]) {
        Some(p) => world
            .get_component::<O::Global>(p)
            .map(|value| *value)
            .unwrap_or_else(O::global_identity),
        None => O::global_identity(),
    };

    let mut global = base;
    for &e in chain[..=highest_dirty].iter().rev() {
        global = O::combine_global_local(&global, &overlaid_local::<O>(world, e));
    }
    Some(global)
}

/// Reads an entity's local transform, overlaid with any deferred writes from
/// the current script dispatch.
pub(super) fn read_local<O: TransformOverlayOps>(entity: FfiEntity) -> Result<O::Local, StatusCode> {
    access::with_alive_entity(Entity::from(entity), |world, e| {
        let Some(lt) = world.get_component::<O::Local>(e) else {
            set_last_error(O::MISSING_LOCAL);
            return Err(StatusCode::ComponentNotFound);
        };
        let mut lt = *lt;
        if script_commands::is_deferred()
            && let Some(pending) = O::overlay_get(e)
        {
            O::apply_pending(&mut lt, &pending);
        }
        Ok(lt)
    })
}

/// Reads an entity's world-space transform using same-frame overlay read-through.
pub(super) fn read_global<O: TransformOverlayOps>(entity: FfiEntity) -> Result<O::Global, StatusCode> {
    access::with_alive_entity(Entity::from(entity), |world, e| {
        if let Some(gt) = overlaid_global_transform::<O>(world, e) {
            return Ok(gt);
        }
        match world.get_component::<O::Global>(e) {
            Some(gt) => Ok(*gt),
            None => {
                set_last_error(O::MISSING_GLOBAL);
                Err(StatusCode::ComponentNotFound)
            }
        }
    })
}

/// Writes an entity's full local transform, inserting the component if absent
/// and checking node dimension guards.
pub(super) fn write_transform<O: TransformOverlayOps>(entity: FfiEntity, ffi_t: O::FfiTransform) -> StatusCode {
    let e = Entity::from(entity);
    if let Some(status) = access::guard_transform_insert(e, O::DIMENSION) {
        return status;
    }
    if script_commands::is_deferred() {
        O::overlay_record_transform(e, ffi_t);
        access::enqueue(O::set_transform_command(e, ffi_t));
        return StatusCode::Ok;
    }
    match access::insert_component(e, O::local_from_ffi(ffi_t)) {
        StatusCode::Ok => StatusCode::Ok,
        StatusCode::EntityDead => {
            set_last_error("entity is not alive");
            StatusCode::EntityDead
        }
        StatusCode::InternalError => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
        status => status,
    }
}

/// Writes an out value after checking `out` is non-null.
pub(super) fn write_checked_out<T>(out: Out<'_, T>, value: Result<T, StatusCode>) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    write_result(out, value)
}

/// Patches a subset of fields on an entity's existing `Local` component (either
/// by recording the overlay + enqueueing `command` in deferred mode, or
/// mutating in place immediately).
pub(super) fn patch_local<O: TransformOverlayOps>(
    entity: FfiEntity,
    overlay_record: impl FnOnce(Entity),
    command: impl FnOnce(Entity) -> CoreCommand,
    mutate: impl FnOnce(&mut O::Local),
) -> StatusCode {
    let e = Entity::from(entity);
    if script_commands::is_deferred() {
        overlay_record(e);
        access::enqueue(command(e));
        return StatusCode::Ok;
    }
    access::write_component_or_report::<O::Local, ()>(e, O::MISSING_LOCAL, mutate)
        .err()
        .unwrap_or(StatusCode::Ok)
}

/// Reads a batch of per-entity values using the shared slice/status convention.
///
/// # Safety
///
/// When `count > 0`, `entities`, `out`, and (if non-null) `statuses` must each
/// point to `count` appropriately aligned elements.
pub(super) unsafe fn get_batch<T>(
    entities: *const FfiEntity,
    out: *mut T,
    statuses: *mut StatusCode,
    count: usize,
    mut read: impl FnMut(FfiEntity) -> Result<T, StatusCode>,
) -> StatusCode {
    // SAFETY: caller passes `entities` as `count` readable entities.
    let entities = match unsafe { slice(entities, count) } {
        Ok(entities) => entities,
        Err(err) => return report("entities", err),
    };
    // SAFETY: caller passes `out` as `count` writable outputs.
    let out = match unsafe { out_slice(out, count) } {
        Ok(out) => out,
        Err(err) => return report("out", err),
    };
    // SAFETY: caller passes `statuses` as `count` writable statuses, or null.
    let statuses = match unsafe { query_out_slice(statuses, count) } {
        Ok(statuses) => statuses,
        Err(err) => return report("statuses", err),
    };
    let items = entities.iter().copied().zip(out);
    each_status(items, statuses, |(entity, slot)| {
        write_result(Out::from(slot), read(entity))
    })
}

/// Writes a batch of per-entity values using the shared slice/status convention.
///
/// # Safety
///
/// When `count > 0`, `entities`, `values`, and (if non-null) `statuses` must
/// each point to `count` appropriately aligned elements.
pub(super) unsafe fn set_batch<T: Copy>(
    entities: *const FfiEntity,
    values: *const T,
    statuses: *mut StatusCode,
    count: usize,
    values_name: &'static str,
    mut write: impl FnMut(FfiEntity, T) -> StatusCode,
) -> StatusCode {
    // SAFETY: caller passes `entities` as `count` readable entities.
    let entities = match unsafe { slice(entities, count) } {
        Ok(entities) => entities,
        Err(err) => return report("entities", err),
    };
    // SAFETY: caller passes `values` as `count` readable inputs.
    let values = match unsafe { slice(values, count) } {
        Ok(values) => values,
        Err(err) => return report(values_name, err),
    };
    // SAFETY: caller passes `statuses` as `count` writable statuses, or null.
    let statuses = match unsafe { query_out_slice(statuses, count) } {
        Ok(statuses) => statuses,
        Err(err) => return report("statuses", err),
    };
    let items = entities.iter().copied().zip(values.iter().copied());
    each_status(items, statuses, |(entity, value)| write(entity, value))
}
