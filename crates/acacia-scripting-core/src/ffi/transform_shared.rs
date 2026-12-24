use acacia_core::Entity;
use acacia_ecs::engine::WorldPlacedComponents;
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
/// deep hierarchy reads the stored world transform instead of looping forever.
/// It is generous relative to any real scene hierarchy.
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

    /// Whether the local transform or parent of `entity` changed since world
    /// transforms were last propagated.
    fn changed(world: &World, entity: Entity) -> bool;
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

/// The parent whose world transform places `entity`, read through the pending
/// writes when `overlaid`.
#[inline]
fn parent_of<O: TransformOverlayOps>(world: &World, entity: Entity, overlaid: bool) -> Option<Entity> {
    overlaid
        .then(|| script_commands::overlay_get_parent(entity))
        .flatten()
        .unwrap_or_else(|| world.get_component::<Parent>(entity).map(|p| p.0))
        .filter(|&parent| {
            world.get_component::<O::Local>(parent).is_some()
                || world.get_component::<O::Global>(parent).is_some()
                || (overlaid && O::overlay_get(parent).is_some())
        })
}

#[inline]
fn entity_is_overlay_dirty<O: TransformOverlayOps>(entity: Entity) -> bool {
    O::overlay_get(entity).is_some() || script_commands::overlay_get_parent(entity).is_some()
}

/// The local transform of `entity`, with its pending writes when `overlaid`.
#[inline]
fn local_of<O: TransformOverlayOps>(world: &World, entity: Entity, overlaid: bool) -> O::Local {
    let mut local = world
        .get_component::<O::Local>(entity)
        .map(|value| *value)
        .unwrap_or_else(O::local_identity);
    if let Some(pending) = overlaid.then(|| O::overlay_get(entity)).flatten() {
        O::apply_pending(&mut local, &pending);
    }
    local
}

/// The number of parents between `entity` and its highest ancestor, itself
/// included, whose stored world transform is behind: a write to it is pending
/// in this callback, or was applied since world transforms were last
/// propagated. `None` when every stored transform on the way up is current.
///
/// The walk ends at a node its local transform does not place, whose stored
/// world transform is the only one it has.
fn highest_behind<O: TransformOverlayOps>(world: &World, entity: Entity, overlaid: bool) -> Option<usize> {
    let placed = world.get_resource::<WorldPlacedComponents>();
    let mut highest = None;
    let mut node = entity;
    for depth in 0..MAX_ANCESTOR_WALK {
        let has_local = world.get_component::<O::Local>(node).is_some() || (overlaid && O::overlay_get(node).is_some());
        if !has_local || placed.as_ref().is_some_and(|placed| placed.place(world, node)) {
            return highest;
        }
        if (overlaid && entity_is_overlay_dirty::<O>(node)) || O::changed(world, node) {
            highest = Some(depth);
        }
        match parent_of::<O>(world, node, overlaid) {
            Some(parent) => node = parent,
            None => return highest,
        }
    }
    None
}

/// The world transform of `entity` as of now, or `None` when it has none.
///
/// Propagation stores world transforms once a frame. This composes the ones
/// that changed since then from their local transforms, and with a callback
/// running, from the callback's own pending writes and reparents too.
pub(super) fn world_transform<O: TransformOverlayOps>(world: &World, entity: Entity) -> Option<O::Global> {
    let stored = *world.get_component::<O::Global>(entity)?;
    let overlaid = script_commands::is_deferred() && !O::overlay_or_parent_empty();
    let Some(highest) = highest_behind::<O>(world, entity, overlaid) else {
        return Some(stored);
    };

    let mut chain = Vec::with_capacity(highest + 1);
    let mut above = Some(entity);
    while let Some(node) = above.filter(|_| chain.len() <= highest) {
        chain.push(node);
        above = parent_of::<O>(world, node, overlaid);
    }
    let base = above
        .and_then(|parent| world.get_component::<O::Global>(parent).map(|value| *value))
        .unwrap_or_else(O::global_identity);
    Some(chain.iter().rev().fold(base, |parent, &node| {
        O::combine_global_local(&parent, &local_of::<O>(world, node, overlaid))
    }))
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

/// Reads an entity's world-space transform as of now.
pub(super) fn read_global<O: TransformOverlayOps>(entity: FfiEntity) -> Result<O::Global, StatusCode> {
    access::with_alive_entity(Entity::from(entity), |world, e| {
        world_transform::<O>(world, e).ok_or_else(|| {
            set_last_error(O::MISSING_GLOBAL);
            StatusCode::ComponentNotFound
        })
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
