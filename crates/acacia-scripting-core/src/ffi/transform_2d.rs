//! FFI for 2D transform components. Parallels `ffi/transform3d.rs`.
//!
//! All rotation values cross the FFI in **radians**. C# wrappers convert to
//! degrees on the managed side per the pinned 2D conventions.

use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use acacia_ecs::world::World;
use glam::Vec2;

use crate::error_buffer::set_last_error;
use crate::ffi::{access, world_ptr::with_world};
use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiTransform2D, FfiVec2};

/// Upper bound on the 2D ancestor walk. The chain is normally a handful of
/// nodes; this only exists so a transient overlay-induced cycle or a
/// pathologically deep hierarchy stops the overlay recompute instead of looping
/// forever. Matches the 3D read-through's cap.
const MAX_ANCESTOR_WALK: usize = 4096;

/// Resolve `entity`'s parent for the same-frame read-through: a pending reparent
/// (parent overlay) wins over the live `Parent` component. Mirrors
/// `acacia_entity_get_parent`'s precedence so the walk follows the hierarchy the
/// frame's writes are building. The 2D hierarchy shares the `Parent`/`Children`
/// components with 3D, so this resolution is identical to the 3D side.
#[inline]
fn overlaid_parent_2d(world: &World, entity: acacia_core::Entity) -> Option<acacia_core::Entity> {
    crate::script_commands::overlay_get_parent(entity).unwrap_or_else(|| {
        world
            .get_component::<acacia_ecs::hierarchy::Parent>(entity)
            .map(|p| p.0)
    })
}

/// `true` when `entity` carries any pending 2D transform or parent overlay this
/// frame — i.e. a same-frame script write that 2D propagation has not yet
/// applied. (A pending 3D transform overlay cannot affect a 2D descendant; see
/// [`crate::script_commands::transform_2d_or_parent_overlay_is_empty`].)
#[inline]
fn entity_is_overlay_dirty_2d(entity: acacia_core::Entity) -> bool {
    crate::script_commands::overlay_get_2d(entity).is_some()
        || crate::script_commands::overlay_get_parent(entity).is_some()
}

/// The overlaid local 2D transform of `entity`: overlay fields merged over the
/// live `LocalTransform2D` (or identity if the entity somehow lacks a live
/// local).
#[inline]
fn overlaid_local_2d(world: &World, entity: acacia_core::Entity) -> LocalTransform2D {
    let mut local = world
        .get_component::<LocalTransform2D>(entity)
        .copied()
        .unwrap_or_else(LocalTransform2D::identity);
    if let Some(pending) = crate::script_commands::overlay_get_2d(entity) {
        if let Some(p) = pending.position {
            local.position = p;
        }
        if let Some(r) = pending.rotation {
            local.rotation = r;
        }
        if let Some(s) = pending.scale {
            local.scale = s;
        }
    }
    local
}

/// Read-through world transform for the 2D global-space getters. The 2D analog
/// of `overlaid_global_transform_3d`.
///
/// During deferred dispatch a script's writes are recorded in the 2D transform
/// overlay (see [`acacia_entity_set_position_2d`] /
/// [`acacia_entity_set_transform_2d`]) and the parent overlay (pending
/// reparents). The world-space getters (`GlobalTransform2D`) are otherwise only
/// refreshed by 2D transform propagation, which runs in a later phase, so
/// without this they would return the start-of-phase (stale) world value within
/// the same frame.
///
/// This recomputes `entity`'s world transform so it reflects every same-frame
/// overlay write on `entity` AND on every ancestor of `entity` — transform
/// field writes and pending reparents alike — exactly as propagation will at
/// flush:
///
/// 1. Walk up from `entity` using overlay-parent-then-live-parent at each step
///    (a pending reparent changes the chain itself), recording the chain.
/// 2. Find the HIGHEST ancestor in the chain carrying any pending 2D transform
///    or parent overlay. Above it, the live `GlobalTransform2D` is valid.
/// 3. Take that ancestor's parent's live global as the base (identity for a
///    root), then recombine downward through each chain entity's overlaid local
///    via [`GlobalTransform2D::combined_with_local`] — the same affine
///    composition, in the same order, that propagation uses. Same-frame reads
///    therefore agree with the post-flush propagated globals (exact bar f32
///    decomposition noise; see the flush-equivalence golden test).
///
/// Fast paths: the getters skip this entirely when the overlay holds no pending
/// 2D transform/parent writes at all (see
/// [`crate::script_commands::transform_2d_or_parent_overlay_is_empty`]); and
/// this returns `None` when the walk finds no dirty ancestor and `entity` itself
/// is clean, so an untouched entity in a frame that wrote elsewhere still reads
/// its live global directly.
///
/// Robustness: the walk is bounded by [`MAX_ANCESTOR_WALK`] and a visited check,
/// so a transient overlay-induced cycle or dangling parent stops the overlay
/// recompute instead of hanging. A missing live `GlobalTransform2D` on `entity`
/// preserves the caller's `ComponentNotFound` semantics; a missing global on the
/// base ancestor's parent uses identity, matching propagation's missing-parent
/// guard.
///
/// Returns `None` when not in deferred mode, when neither `entity` nor any
/// ancestor is overlay-dirty, or when `entity` has no live `GlobalTransform2D`.
fn overlaid_global_transform_2d(
    world: &World,
    entity: acacia_core::Entity,
) -> Option<GlobalTransform2D> {
    if !crate::script_commands::is_deferred() {
        return None;
    }
    // Hot path: a frame with no pending 2D transform/parent writes anywhere
    // cannot have a dirty ancestor, so skip the walk and let the caller read the
    // live global. Two cheap thread-local emptiness checks.
    if crate::script_commands::transform_2d_or_parent_overlay_is_empty() {
        return None;
    }
    // The read-through only overlays a *live* component; if the entity has no
    // GlobalTransform2D the caller reports ComponentNotFound, unchanged.
    world.get_component::<GlobalTransform2D>(entity)?;

    // Walk up the (overlay-aware) ancestor chain, recording it bottom-to-top.
    // Track the index of the HIGHEST overlay-dirty entity; everything strictly
    // above it has a valid live global. A visited set + depth cap bound
    // transient cycles/dangling parents.
    let mut chain: Vec<acacia_core::Entity> = Vec::new();
    let mut visited: std::collections::HashSet<acacia_core::Entity> =
        std::collections::HashSet::new();
    let mut highest_dirty: Option<usize> = None;

    let mut cursor = Some(entity);
    while let Some(e) = cursor {
        if chain.len() >= MAX_ANCESTOR_WALK || !visited.insert(e) {
            // Cycle or pathological depth: stop the overlay recompute.
            return None;
        }
        if entity_is_overlay_dirty_2d(e) {
            highest_dirty = Some(chain.len());
        }
        chain.push(e);
        cursor = overlaid_parent_2d(world, e);
    }

    // No dirty entity anywhere on the chain (including `entity` itself): the live
    // global is already correct, so let the caller read it directly.
    let highest_dirty = highest_dirty?;

    // `chain` is bottom (`entity`, index 0) to top (root, last). The base is the
    // live global of the highest-dirty ancestor's PARENT; everything from that
    // parent upward is clean this frame, so its live global is authoritative.
    // Identity when the highest-dirty entity is itself a root.
    let base = match overlaid_parent_2d(world, chain[highest_dirty]) {
        Some(p) => world
            .get_component::<GlobalTransform2D>(p)
            .copied()
            .unwrap_or_else(GlobalTransform2D::identity),
        None => GlobalTransform2D::identity(),
    };

    // Recombine downward from the highest-dirty ancestor to `entity` (index 0),
    // overlaying each entity's local — exactly the order and math propagation
    // applies, so the same-frame read matches the next-frame propagated value.
    let mut global = base;
    for &e in chain[..=highest_dirty].iter().rev() {
        global = global.combined_with_local(&overlaid_local_2d(world, e));
    }
    Some(global)
}

fn ffi_vec2(v: Vec2) -> FfiVec2 {
    FfiVec2 { x: v.x, y: v.y }
}

fn vec2_from_ffi(v: FfiVec2) -> Vec2 {
    Vec2::new(v.x, v.y)
}

fn ffi_transform_2d(t: LocalTransform2D) -> FfiTransform2D {
    FfiTransform2D {
        position: ffi_vec2(t.position),
        rotation: t.rotation,
        scale: ffi_vec2(t.scale),
    }
}

fn ffi_transform_2d_from_global(t: GlobalTransform2D) -> FfiTransform2D {
    FfiTransform2D {
        position: ffi_vec2(t.position),
        rotation: t.rotation,
        scale: ffi_vec2(t.scale),
    }
}

fn local_2d_from_ffi(t: FfiTransform2D) -> LocalTransform2D {
    LocalTransform2D {
        position: vec2_from_ffi(t.position),
        rotation: t.rotation,
        scale: vec2_from_ffi(t.scale),
    }
}

/// Copy the entity's `LocalTransform2D` into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiTransform2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_transform_2d(
    entity: FfiEntity,
    out: *mut FfiTransform2D,
) -> StatusCode {
    tracing::trace!("acacia_entity_get_transform_2d called entity={:?}", entity);
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<LocalTransform2D>(e) {
            Some(lt) => {
                let mut lt = *lt;
                // Read-through overlay: during deferred dispatch, return this
                // script's own pending writes merged field-wise over the live
                // component so it observes its own writes.
                if crate::script_commands::is_deferred() {
                    if let Some(pending) = crate::script_commands::overlay_get_2d(e) {
                        if let Some(p) = pending.position {
                            lt.position = p;
                        }
                        if let Some(r) = pending.rotation {
                            lt.rotation = r;
                        }
                        if let Some(s) = pending.scale {
                            lt.scale = s;
                        }
                    }
                }
                unsafe { *out = ffi_transform_2d(lt) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no LocalTransform2D");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Overwrite the entity's `LocalTransform2D`. Adds the component if absent.
///
/// # Safety
///
/// `transform` must point to a valid, readable `FfiTransform2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_transform_2d(
    entity: FfiEntity,
    transform: *const FfiTransform2D,
) -> StatusCode {
    tracing::trace!("acacia_entity_set_transform_2d called entity={:?}", entity);
    if transform.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let e = acacia_core::Entity::from(entity);
    let ffi_t = unsafe { *transform };

    // The dimension marker is authoritative: refuse to insert a 2D transform
    // onto a general or 3D node.
    if let Some(status) = access::guard_transform_insert(e, crate::node_guard::DIMENSION_2D) {
        return status;
    }

    if crate::script_commands::is_deferred() {
        crate::script_commands::overlay_record_transform_2d(e, ffi_t);
        access::enqueue(crate::script_commands::CoreCommand::SetTransform2D {
            entity: e,
            transform: ffi_t,
        });
        return StatusCode::Ok;
    }

    match access::insert_component(e, local_2d_from_ffi(ffi_t)) {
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

/// Overwrite a batch of entities' `LocalTransform2D` components.
///
/// Each item follows [`acacia_entity_set_transform_2d`] semantics, including
/// deferred read-through overlay recording and node-dimension guards. When
/// `statuses` is non-null, it receives one status per item. The return value is
/// `Ok` only when every item succeeds; otherwise it is the first failing item
/// status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `transforms` must point to `count` readable
/// `FfiTransform2D` values. `statuses`, when non-null, must point to `count`
/// writable `StatusCode` values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_transform_2d_batch(
    entities: *const FfiEntity,
    transforms: *const FfiTransform2D,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entities pointer");
        return StatusCode::InvalidArgument;
    }
    if transforms.is_null() {
        set_last_error("null transforms pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let transforms = unsafe { std::slice::from_raw_parts(transforms, count) };
    let mut first_failure = StatusCode::Ok;

    for (index, (&entity, transform)) in entities.iter().zip(transforms.iter()).enumerate() {
        let status = unsafe { acacia_entity_set_transform_2d(entity, transform) };
        if !statuses.is_null() {
            unsafe {
                *statuses.add(index) = status;
            }
        }
        if first_failure == StatusCode::Ok && status != StatusCode::Ok {
            first_failure = status;
        }
    }

    first_failure
}

/// Read the position component of the entity's `LocalTransform2D`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_position_2d(
    entity: FfiEntity,
    out: *mut FfiVec2,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<LocalTransform2D>(e) {
            Some(lt) => {
                let mut position = lt.position;
                // Read-through overlay: return this script's own pending
                // position write during deferred dispatch.
                if crate::script_commands::is_deferred() {
                    if let Some(pending) = crate::script_commands::overlay_get_2d(e) {
                        if let Some(p) = pending.position {
                            position = p;
                        }
                    }
                }
                unsafe { *out = ffi_vec2(position) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no LocalTransform2D");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Write the position component of the entity's `LocalTransform2D`. The entity
/// must already have a `LocalTransform2D` component.
///
/// # Safety
///
/// `position` must point to a valid, readable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_position_2d(
    entity: FfiEntity,
    position: *const FfiVec2,
) -> StatusCode {
    if position.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let pos = vec2_from_ffi(unsafe { *position });
    let e = acacia_core::Entity::from(entity);

    if crate::script_commands::is_deferred() {
        crate::script_commands::overlay_record_position_2d(e, pos);
        access::enqueue(crate::script_commands::CoreCommand::SetPosition2D {
            entity: e,
            position: [pos.x, pos.y],
        });
        return StatusCode::Ok;
    }

    let existing = with_world(|w| {
        if !w.is_alive(e) {
            return None;
        }
        w.get_component::<LocalTransform2D>(e).copied()
    });
    let Some(maybe_lt) = existing else {
        set_last_error("no world pointer set");
        return StatusCode::InternalError;
    };
    let Some(mut updated) = maybe_lt else {
        set_last_error("entity has no LocalTransform2D");
        return StatusCode::ComponentNotFound;
    };
    updated.position = pos;
    match access::insert_component(e, updated) {
        StatusCode::Ok => StatusCode::Ok,
        StatusCode::EntityDead => {
            set_last_error("entity is not alive");
            StatusCode::EntityDead
        }
        s => s,
    }
}

/// Read local 2D positions for a batch of entities.
///
/// Each item follows [`acacia_entity_get_position_2d`] semantics. When
/// `statuses` is non-null, it receives one status per item. Failed items leave
/// the corresponding output position unchanged. The return value is `Ok` only
/// when every item succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable `FfiVec2`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_position_2d_batch(
    entities: *const FfiEntity,
    out: *mut FfiVec2,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entities pointer");
        return StatusCode::InvalidArgument;
    }
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let out = unsafe { std::slice::from_raw_parts_mut(out, count) };
    let mut first_failure = StatusCode::Ok;

    for (index, (&entity, out_position)) in entities.iter().zip(out.iter_mut()).enumerate() {
        let status = unsafe { acacia_entity_get_position_2d(entity, out_position) };
        if !statuses.is_null() {
            unsafe {
                *statuses.add(index) = status;
            }
        }
        if first_failure == StatusCode::Ok && status != StatusCode::Ok {
            first_failure = status;
        }
    }

    first_failure
}

/// Write local 2D positions for a batch of entities.
///
/// Each item follows [`acacia_entity_set_position_2d`] semantics, including
/// deferred read-through overlay recording. When `statuses` is non-null, it
/// receives one status per item. The return value is `Ok` only when every item
/// succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `positions` must point to `count` readable `FfiVec2`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_position_2d_batch(
    entities: *const FfiEntity,
    positions: *const FfiVec2,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entities pointer");
        return StatusCode::InvalidArgument;
    }
    if positions.is_null() {
        set_last_error("null positions pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let positions = unsafe { std::slice::from_raw_parts(positions, count) };
    let mut first_failure = StatusCode::Ok;

    for (index, (&entity, position)) in entities.iter().zip(positions.iter()).enumerate() {
        let status = unsafe { acacia_entity_set_position_2d(entity, position) };
        if !statuses.is_null() {
            unsafe {
                *statuses.add(index) = status;
            }
        }
        if first_failure == StatusCode::Ok && status != StatusCode::Ok {
            first_failure = status;
        }
    }

    first_failure
}

/// Read the entity's local 2D rotation (radians).
///
/// # Safety
///
/// `out` must point to a valid, writable `f32`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_rotation_2d(
    entity: FfiEntity,
    out: *mut f32,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<LocalTransform2D>(e) {
            Some(lt) => {
                let mut rotation = lt.rotation;
                // Read-through overlay: return this script's own pending
                // rotation write during deferred dispatch.
                if crate::script_commands::is_deferred() {
                    if let Some(pending) = crate::script_commands::overlay_get_2d(e) {
                        if let Some(r) = pending.rotation {
                            rotation = r;
                        }
                    }
                }
                unsafe { *out = rotation };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no LocalTransform2D");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Write the entity's local 2D rotation (radians).
///
/// # Safety
///
/// `rotation` must point to a valid, readable `f32`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_rotation_2d(
    entity: FfiEntity,
    rotation: *const f32,
) -> StatusCode {
    if rotation.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let new_rot = unsafe { *rotation };
    let e = acacia_core::Entity::from(entity);

    if crate::script_commands::is_deferred() {
        crate::script_commands::overlay_record_rotation_2d(e, new_rot);
        access::enqueue(crate::script_commands::CoreCommand::SetRotation2D {
            entity: e,
            rotation: new_rot,
        });
        return StatusCode::Ok;
    }

    if let Some(lt) = with_world(|w| w.get_component::<LocalTransform2D>(e).copied()).flatten() {
        let mut updated = lt;
        updated.rotation = new_rot;
        match access::insert_component(e, updated) {
            StatusCode::Ok => StatusCode::Ok,
            s => s,
        }
    } else {
        set_last_error("entity has no LocalTransform2D");
        StatusCode::ComponentNotFound
    }
}

/// Read local 2D rotations for a batch of entities.
///
/// Each item follows [`acacia_entity_get_rotation_2d`] semantics. When
/// `statuses` is non-null, it receives one status per item. Failed items leave
/// the corresponding output rotation unchanged. The return value is `Ok` only
/// when every item succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable `f32` values.
/// `statuses`, when non-null, must point to `count` writable `StatusCode`
/// values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_rotation_2d_batch(
    entities: *const FfiEntity,
    out: *mut f32,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entities pointer");
        return StatusCode::InvalidArgument;
    }
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let out = unsafe { std::slice::from_raw_parts_mut(out, count) };
    let mut first_failure = StatusCode::Ok;

    for (index, (&entity, out_rotation)) in entities.iter().zip(out.iter_mut()).enumerate() {
        let status = unsafe { acacia_entity_get_rotation_2d(entity, out_rotation) };
        if !statuses.is_null() {
            unsafe {
                *statuses.add(index) = status;
            }
        }
        if first_failure == StatusCode::Ok && status != StatusCode::Ok {
            first_failure = status;
        }
    }

    first_failure
}

/// Write local 2D rotations for a batch of entities.
///
/// Each item follows [`acacia_entity_set_rotation_2d`] semantics, including
/// deferred read-through overlay recording. When `statuses` is non-null, it
/// receives one status per item. The return value is `Ok` only when every item
/// succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `rotations` must point to `count` readable `f32`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_rotation_2d_batch(
    entities: *const FfiEntity,
    rotations: *const f32,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entities pointer");
        return StatusCode::InvalidArgument;
    }
    if rotations.is_null() {
        set_last_error("null rotations pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let rotations = unsafe { std::slice::from_raw_parts(rotations, count) };
    let mut first_failure = StatusCode::Ok;

    for (index, (&entity, rotation)) in entities.iter().zip(rotations.iter()).enumerate() {
        let status = unsafe { acacia_entity_set_rotation_2d(entity, rotation) };
        if !statuses.is_null() {
            unsafe {
                *statuses.add(index) = status;
            }
        }
        if first_failure == StatusCode::Ok && status != StatusCode::Ok {
            first_failure = status;
        }
    }

    first_failure
}

/// Read the entity's computed world-space 2D transform.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiTransform2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_global_transform_2d(
    entity: FfiEntity,
    out: *mut FfiTransform2D,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        // Same-frame read-through: reflect this script's own and any ancestor's
        // pending writes, composed exactly as propagation will at flush.
        if let Some(gt) = overlaid_global_transform_2d(world, e) {
            unsafe { *out = ffi_transform_2d_from_global(gt) };
            return StatusCode::Ok;
        }
        match world.get_component::<GlobalTransform2D>(e) {
            Some(gt) => {
                unsafe { *out = ffi_transform_2d_from_global(*gt) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no GlobalTransform2D");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Copy a batch of entities' `GlobalTransform2D` values.
///
/// Each item follows [`acacia_entity_get_global_transform_2d`] semantics,
/// including deferred global read-through. When `statuses` is non-null, it
/// receives one status per item. Failed items leave the corresponding output
/// transform unchanged. The return value is `Ok` only when every item succeeds;
/// otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable
/// `FfiTransform2D` values. `statuses`, when non-null, must point to `count`
/// writable `StatusCode` values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_global_transform_2d_batch(
    entities: *const FfiEntity,
    out: *mut FfiTransform2D,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entities pointer");
        return StatusCode::InvalidArgument;
    }
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let out = unsafe { std::slice::from_raw_parts_mut(out, count) };
    let mut first_failure = StatusCode::Ok;

    for (index, (&entity, out_transform)) in entities.iter().zip(out.iter_mut()).enumerate() {
        let status = unsafe { acacia_entity_get_global_transform_2d(entity, out_transform) };
        if !statuses.is_null() {
            unsafe {
                *statuses.add(index) = status;
            }
        }
        if first_failure == StatusCode::Ok && status != StatusCode::Ok {
            first_failure = status;
        }
    }

    first_failure
}

/// Read the entity's world-space 2D position.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_global_position_2d(
    entity: FfiEntity,
    out: *mut FfiVec2,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        // Same-frame read-through: reflect this script's own and any ancestor's
        // pending writes, composed exactly as propagation will at flush.
        if let Some(gt) = overlaid_global_transform_2d(world, e) {
            unsafe { *out = ffi_vec2(gt.position) };
            return StatusCode::Ok;
        }
        match world.get_component::<GlobalTransform2D>(e) {
            Some(gt) => {
                unsafe { *out = ffi_vec2(gt.position) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no GlobalTransform2D");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the entity's world-space 2D rotation (radians).
///
/// # Safety
///
/// `out` must point to a valid, writable `f32`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_global_rotation_2d(
    entity: FfiEntity,
    out: *mut f32,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        // Same-frame read-through: reflect this script's own and any ancestor's
        // pending writes, composed exactly as propagation will at flush.
        if let Some(gt) = overlaid_global_transform_2d(world, e) {
            unsafe { *out = gt.rotation };
            return StatusCode::Ok;
        }
        match world.get_component::<GlobalTransform2D>(e) {
            Some(gt) => {
                unsafe { *out = gt.rotation };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no GlobalTransform2D");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read world-space 2D positions for a batch of entities.
///
/// Each item follows [`acacia_entity_get_global_position_2d`] semantics,
/// including deferred global read-through. When `statuses` is non-null, it
/// receives one status per item. Failed items leave the corresponding output
/// position unchanged. The return value is `Ok` only when every item succeeds;
/// otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable `FfiVec2`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_global_position_2d_batch(
    entities: *const FfiEntity,
    out: *mut FfiVec2,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entities pointer");
        return StatusCode::InvalidArgument;
    }
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let out = unsafe { std::slice::from_raw_parts_mut(out, count) };
    let mut first_failure = StatusCode::Ok;

    for (index, (&entity, out_position)) in entities.iter().zip(out.iter_mut()).enumerate() {
        let status = unsafe { acacia_entity_get_global_position_2d(entity, out_position) };
        if !statuses.is_null() {
            unsafe {
                *statuses.add(index) = status;
            }
        }
        if first_failure == StatusCode::Ok && status != StatusCode::Ok {
            first_failure = status;
        }
    }

    first_failure
}

/// Read world-space 2D rotations for a batch of entities.
///
/// Each item follows [`acacia_entity_get_global_rotation_2d`] semantics,
/// including deferred global read-through. When `statuses` is non-null, it
/// receives one status per item. Failed items leave the corresponding output
/// rotation unchanged. The return value is `Ok` only when every item succeeds;
/// otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable `f32` values.
/// `statuses`, when non-null, must point to `count` writable `StatusCode`
/// values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_global_rotation_2d_batch(
    entities: *const FfiEntity,
    out: *mut f32,
    statuses: *mut StatusCode,
    count: usize,
) -> StatusCode {
    if count == 0 {
        return StatusCode::Ok;
    }
    if entities.is_null() {
        set_last_error("null entities pointer");
        return StatusCode::InvalidArgument;
    }
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let entities = unsafe { std::slice::from_raw_parts(entities, count) };
    let out = unsafe { std::slice::from_raw_parts_mut(out, count) };
    let mut first_failure = StatusCode::Ok;

    for (index, (&entity, out_rotation)) in entities.iter().zip(out.iter_mut()).enumerate() {
        let status = unsafe { acacia_entity_get_global_rotation_2d(entity, out_rotation) };
        if !statuses.is_null() {
            unsafe {
                *statuses.add(index) = status;
            }
        }
        if first_failure == StatusCode::Ok && status != StatusCode::Ok {
            first_failure = status;
        }
    }

    first_failure
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use crate::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
    };
    use acacia_ecs::world::World;

    /// Reset all thread-local dispatch state and build a world with a single
    /// entity owning a `LocalTransform2D` with distinct, non-default fields.
    fn setup() -> (World, FfiEntity) {
        clear_world_ptr();
        exit_deferred();
        let _ = take_commands();
        end_script_overlay();

        let mut world = World::new();
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        let entity = world.spawn();
        world.add_component(
            entity,
            LocalTransform2D {
                position: Vec2::new(0.0, 0.0),
                rotation: 1.0,
                scale: Vec2::new(2.0, 3.0),
            },
        );
        (world, FfiEntity::from(entity))
    }

    fn get_position(entity: FfiEntity) -> FfiVec2 {
        let mut out = FfiVec2 {
            x: f32::NAN,
            y: f32::NAN,
        };
        let status = unsafe { acacia_entity_get_position_2d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    fn get_rotation(entity: FfiEntity) -> f32 {
        let mut out = f32::NAN;
        let status = unsafe { acacia_entity_get_rotation_2d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    fn get_transform(entity: FfiEntity) -> FfiTransform2D {
        let mut out = FfiTransform2D {
            position: FfiVec2 {
                x: f32::NAN,
                y: f32::NAN,
            },
            rotation: f32::NAN,
            scale: FfiVec2 {
                x: f32::NAN,
                y: f32::NAN,
            },
        };
        let status = unsafe { acacia_entity_get_transform_2d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    fn set_position(entity: FfiEntity, x: f32, y: f32) {
        let pos = FfiVec2 { x, y };
        let status = unsafe { acacia_entity_set_position_2d(entity, &pos) };
        assert_eq!(status, StatusCode::Ok);
    }

    fn set_rotation(entity: FfiEntity, rot: f32) {
        let status = unsafe { acacia_entity_set_rotation_2d(entity, &rot) };
        assert_eq!(status, StatusCode::Ok);
    }

    fn set_transform(entity: FfiEntity, t: FfiTransform2D) {
        let status = unsafe { acacia_entity_set_transform_2d(entity, &t) };
        assert_eq!(status, StatusCode::Ok);
    }

    fn sample_transform(x: f32, y: f32) -> FfiTransform2D {
        FfiTransform2D {
            position: FfiVec2 { x, y },
            rotation: 1.5,
            scale: FfiVec2 { x: 3.0, y: 4.0 },
        }
    }

    #[test]
    fn set_transform_2d_batch_deferred_reads_through_and_flushes() {
        let (mut world, entity) = setup();
        let e = acacia_core::Entity::from(entity);
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        let entities = [entity];
        let transforms = [sample_transform(8.0, 9.0)];
        let mut statuses = [StatusCode::InternalError];
        let status = unsafe {
            acacia_entity_set_transform_2d_batch(
                entities.as_ptr(),
                transforms.as_ptr(),
                statuses.as_mut_ptr(),
                entities.len(),
            )
        };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(statuses, [StatusCode::Ok]);
        assert_eq!(get_transform(entity), transforms[0]);
        assert_eq!(
            world.get_component::<LocalTransform2D>(e).unwrap().position,
            Vec2::ZERO,
            "deferred batch write must not touch the live world before flush"
        );

        end_script_overlay();
        exit_deferred();
        crate::script_commands::flush_core_commands(&mut world);

        let live = world.get_component::<LocalTransform2D>(e).unwrap();
        assert_eq!(live.position, Vec2::new(8.0, 9.0));
        assert_eq!(live.rotation, 1.5);
        assert_eq!(live.scale, Vec2::new(3.0, 4.0));

        clear_world_ptr();
    }

    #[test]
    fn get_global_transform_2d_batch_reports_partial_statuses() {
        let (mut world, entity) = setup();
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        let e = acacia_core::Entity::from(entity);
        let missing_global = world.spawn();
        world.add_component(
            e,
            GlobalTransform2D {
                position: Vec2::new(11.0, 12.0),
                rotation: 2.0,
                scale: Vec2::new(5.0, 6.0),
            },
        );
        set_world_ptr(&mut world as *mut World);

        let entities = [entity, FfiEntity::from(missing_global)];
        let sentinel = sample_transform(f32::NAN, f32::NAN);
        let mut out = [sentinel, sentinel];
        let mut statuses = [StatusCode::Ok, StatusCode::Ok];
        let status = unsafe {
            acacia_entity_get_global_transform_2d_batch(
                entities.as_ptr(),
                out.as_mut_ptr(),
                statuses.as_mut_ptr(),
                entities.len(),
            )
        };

        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!(statuses[0], StatusCode::Ok);
        assert_eq!(statuses[1], StatusCode::ComponentNotFound);
        assert_eq!(out[0].position, FfiVec2 { x: 11.0, y: 12.0 });
        assert_eq!(out[0].rotation, 2.0);
        assert!(
            out[1].position.x.is_nan(),
            "failed item must leave the corresponding output unchanged"
        );

        clear_world_ptr();
    }

    #[test]
    fn set_position_and_rotation_2d_batches_deferred_read_through_and_flush() {
        let (mut world, entity) = setup();
        let e = acacia_core::Entity::from(entity);
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        let entities = [entity];
        let positions = [FfiVec2 { x: 14.0, y: 15.0 }];
        let rotations = [2.25];
        let mut position_statuses = [StatusCode::InternalError];
        let mut rotation_statuses = [StatusCode::InternalError];

        let position_status = unsafe {
            acacia_entity_set_position_2d_batch(
                entities.as_ptr(),
                positions.as_ptr(),
                position_statuses.as_mut_ptr(),
                entities.len(),
            )
        };
        let rotation_status = unsafe {
            acacia_entity_set_rotation_2d_batch(
                entities.as_ptr(),
                rotations.as_ptr(),
                rotation_statuses.as_mut_ptr(),
                entities.len(),
            )
        };

        assert_eq!(position_status, StatusCode::Ok);
        assert_eq!(rotation_status, StatusCode::Ok);
        assert_eq!(position_statuses, [StatusCode::Ok]);
        assert_eq!(rotation_statuses, [StatusCode::Ok]);
        assert_eq!(get_position(entity), positions[0]);
        assert_eq!(get_rotation(entity), 2.25);
        assert_eq!(
            world.get_component::<LocalTransform2D>(e).unwrap().position,
            Vec2::ZERO,
            "deferred batch write must not touch the live world before flush"
        );
        assert_eq!(
            world.get_component::<LocalTransform2D>(e).unwrap().rotation,
            1.0,
            "deferred batch write must not touch the live world before flush"
        );

        end_script_overlay();
        clear_world_ptr();
        exit_deferred();
        crate::script_commands::flush_core_commands(&mut world);

        let live = world.get_component::<LocalTransform2D>(e).unwrap();
        assert_eq!(live.position, Vec2::new(14.0, 15.0));
        assert_eq!(live.rotation, 2.25);
        assert_eq!(
            live.scale,
            Vec2::new(2.0, 3.0),
            "granular batch writes must preserve other fields"
        );
    }

    #[test]
    fn get_position_and_rotation_2d_batches_report_partial_statuses() {
        let (mut world, entity) = setup();
        let missing_local = world.spawn();
        set_world_ptr(&mut world as *mut World);

        let entities = [entity, FfiEntity::from(missing_local)];
        let sentinel_position = FfiVec2 {
            x: f32::NAN,
            y: f32::NAN,
        };
        let sentinel_rotation = f32::NAN;
        let mut positions = [sentinel_position, sentinel_position];
        let mut rotations = [sentinel_rotation, sentinel_rotation];
        let mut position_statuses = [StatusCode::Ok, StatusCode::Ok];
        let mut rotation_statuses = [StatusCode::Ok, StatusCode::Ok];

        let position_status = unsafe {
            acacia_entity_get_position_2d_batch(
                entities.as_ptr(),
                positions.as_mut_ptr(),
                position_statuses.as_mut_ptr(),
                entities.len(),
            )
        };
        let rotation_status = unsafe {
            acacia_entity_get_rotation_2d_batch(
                entities.as_ptr(),
                rotations.as_mut_ptr(),
                rotation_statuses.as_mut_ptr(),
                entities.len(),
            )
        };

        assert_eq!(position_status, StatusCode::ComponentNotFound);
        assert_eq!(rotation_status, StatusCode::ComponentNotFound);
        assert_eq!(
            position_statuses,
            [StatusCode::Ok, StatusCode::ComponentNotFound]
        );
        assert_eq!(
            rotation_statuses,
            [StatusCode::Ok, StatusCode::ComponentNotFound]
        );
        assert_eq!(positions[0], FfiVec2 { x: 0.0, y: 0.0 });
        assert_eq!(rotations[0], 1.0);
        assert!(
            positions[1].x.is_nan() && rotations[1].is_nan(),
            "failed items must leave outputs unchanged"
        );

        clear_world_ptr();
    }

    #[test]
    fn get_global_position_and_rotation_2d_batches_report_partial_statuses() {
        let (mut world, entity) = setup();
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        let e = acacia_core::Entity::from(entity);
        let missing_global = world.spawn();
        world.add_component(
            e,
            GlobalTransform2D {
                position: Vec2::new(21.0, 22.0),
                rotation: 2.5,
                scale: Vec2::ONE,
            },
        );
        set_world_ptr(&mut world as *mut World);

        let entities = [entity, FfiEntity::from(missing_global)];
        let sentinel_position = FfiVec2 {
            x: f32::NAN,
            y: f32::NAN,
        };
        let sentinel_rotation = f32::NAN;
        let mut positions = [sentinel_position, sentinel_position];
        let mut rotations = [sentinel_rotation, sentinel_rotation];
        let mut position_statuses = [StatusCode::Ok, StatusCode::Ok];
        let mut rotation_statuses = [StatusCode::Ok, StatusCode::Ok];

        let position_status = unsafe {
            acacia_entity_get_global_position_2d_batch(
                entities.as_ptr(),
                positions.as_mut_ptr(),
                position_statuses.as_mut_ptr(),
                entities.len(),
            )
        };
        let rotation_status = unsafe {
            acacia_entity_get_global_rotation_2d_batch(
                entities.as_ptr(),
                rotations.as_mut_ptr(),
                rotation_statuses.as_mut_ptr(),
                entities.len(),
            )
        };

        assert_eq!(position_status, StatusCode::ComponentNotFound);
        assert_eq!(rotation_status, StatusCode::ComponentNotFound);
        assert_eq!(
            position_statuses,
            [StatusCode::Ok, StatusCode::ComponentNotFound]
        );
        assert_eq!(
            rotation_statuses,
            [StatusCode::Ok, StatusCode::ComponentNotFound]
        );
        assert_eq!(positions[0], FfiVec2 { x: 21.0, y: 22.0 });
        assert_eq!(rotations[0], 2.5);
        assert!(
            positions[1].x.is_nan() && rotations[1].is_nan(),
            "failed items must leave outputs unchanged"
        );

        clear_world_ptr();
    }

    /// Read-your-writes: in deferred mode, set_position_2d then get_position_2d
    /// returns the freshly written value within the same overlay scope.
    #[test]
    fn deferred_read_your_writes_position_2d() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        set_position(entity, 5.0, 6.0);
        let pos = get_position(entity);

        assert_eq!(pos, FfiVec2 { x: 5.0, y: 6.0 });

        // The live world is still untouched (write was only deferred + overlaid).
        let live = world
            .get_component::<LocalTransform2D>(acacia_core::Entity::from(entity))
            .unwrap();
        assert_eq!(live.position, Vec2::ZERO, "live world must not be mutated");

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Read-your-writes for the dedicated 2D rotation setter.
    #[test]
    fn deferred_read_your_writes_rotation_2d() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        set_rotation(entity, 2.5);
        assert_eq!(get_rotation(entity), 2.5, "rotation reads through overlay");

        // Live world unchanged (still the start-of-phase 1.0).
        let live = world
            .get_component::<LocalTransform2D>(acacia_core::Entity::from(entity))
            .unwrap();
        assert_eq!(live.rotation, 1.0, "live rotation must not be mutated");

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Move-then-clamp: a read of the just-written value drives a conditional
    /// second write, and the final read composes both writes within one scope.
    #[test]
    fn deferred_move_then_clamp_composes_2d() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // Move far past a clamp ceiling of 10.0 on x.
        set_position(entity, 42.0, 1.0);
        let moved = get_position(entity);
        if moved.x > 10.0 {
            set_position(entity, 10.0, moved.y);
        }
        let clamped = get_position(entity);

        assert_eq!(clamped, FfiVec2 { x: 10.0, y: 1.0 });

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Field merge: writing only position must leave rotation/scale reads
    /// returning the LIVE values, not defaults.
    #[test]
    fn deferred_position_write_merges_over_live_transform_2d() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        set_position(entity, 9.0, 9.0);
        let t = get_transform(entity);

        assert_eq!(
            t.position,
            FfiVec2 { x: 9.0, y: 9.0 },
            "pending position must read through"
        );
        assert_eq!(t.rotation, 1.0, "rotation must come from live component");
        assert_eq!(
            t.scale,
            FfiVec2 { x: 2.0, y: 3.0 },
            "scale must come from live component"
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Cross-script snapshot: script A's pending write must NOT leak into
    /// script B's overlay scope; B sees the start-of-phase snapshot.
    #[test]
    fn deferred_cross_script_sees_snapshot_not_other_scripts_write_2d() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();

        // Script A scope: write and observe its own value.
        begin_script_overlay();
        set_position(entity, 100.0, 0.0);
        assert_eq!(get_position(entity).x, 100.0, "A sees its own write");
        end_script_overlay();

        // Script B scope: must see the live snapshot (0,0), not A's write.
        begin_script_overlay();
        let b_pos = get_position(entity);
        assert_eq!(
            b_pos,
            FfiVec2 { x: 0.0, y: 0.0 },
            "B must see the start-of-phase snapshot, not A's pending write"
        );
        end_script_overlay();

        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Cross-phase visibility: a deferred 2D write is NOT live during the
    /// dispatch scope, but after `flush_core_commands` the live world reflects
    /// it. The overlay is also cleared once the script scope ends.
    #[test]
    fn deferred_write_becomes_live_after_flush_2d() {
        let (mut world, entity) = setup();
        let e = acacia_core::Entity::from(entity);
        set_world_ptr(&mut world as *mut World);
        enter_deferred();

        // Dispatch scope: write is deferred + overlaid, not applied to the world.
        begin_script_overlay();
        set_position(entity, 5.0, 6.0);
        end_script_overlay();

        // Overlay is cleared at scope end; the live world is still untouched.
        assert!(
            crate::script_commands::overlay_get_2d(e).is_none(),
            "overlay must be cleared after the script scope"
        );
        let before = world.get_component::<LocalTransform2D>(e).unwrap();
        assert_eq!(
            before.position,
            Vec2::ZERO,
            "live world must not be mutated before flush"
        );

        // The world pointer must be released before flush takes &mut world.
        clear_world_ptr();
        exit_deferred();

        // Phase-boundary flush applies the buffered write to the live world.
        crate::script_commands::flush_core_commands(&mut world);

        let after = world.get_component::<LocalTransform2D>(e).unwrap();
        assert_eq!(
            after.position,
            Vec2::new(5.0, 6.0),
            "next phase must observe the flushed write"
        );
        // Other fields are preserved by the SetPosition2D flush.
        assert_eq!(
            after.scale,
            Vec2::new(2.0, 3.0),
            "scale must be unchanged by a position-only write"
        );
        assert_eq!(
            after.rotation, 1.0,
            "rotation must be unchanged by a position-only write"
        );
    }

    /// A deferred whole-transform write replaces every field after flush.
    #[test]
    fn deferred_set_transform_replaces_after_flush_2d() {
        let (mut world, entity) = setup();
        let e = acacia_core::Entity::from(entity);
        set_world_ptr(&mut world as *mut World);
        enter_deferred();

        let new_t = FfiTransform2D {
            position: FfiVec2 { x: 7.0, y: 8.0 },
            rotation: 0.5,
            scale: FfiVec2 { x: 4.0, y: 5.0 },
        };

        begin_script_overlay();
        set_transform(entity, new_t);
        // Read-your-writes: all fields reflect the pending whole-transform write.
        let t = get_transform(entity);
        assert_eq!(t, new_t, "whole-transform write must read through");
        end_script_overlay();

        clear_world_ptr();
        exit_deferred();
        crate::script_commands::flush_core_commands(&mut world);

        let after = world.get_component::<LocalTransform2D>(e).unwrap();
        assert_eq!(after.position, Vec2::new(7.0, 8.0));
        assert_eq!(after.rotation, 0.5);
        assert_eq!(after.scale, Vec2::new(4.0, 5.0));
    }

    /// Non-deferred (editor) path is unchanged: set writes the live world
    /// immediately and get reflects it without any overlay or buffered command.
    #[test]
    fn non_deferred_writes_are_immediate_2d() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        // Deferred is OFF (editor path).

        set_position(entity, 3.0, 4.0);
        assert_eq!(get_position(entity), FfiVec2 { x: 3.0, y: 4.0 });

        set_rotation(entity, 0.75);
        assert_eq!(get_rotation(entity), 0.75);

        // Live world reflects the writes immediately.
        let live = world
            .get_component::<LocalTransform2D>(acacia_core::Entity::from(entity))
            .unwrap();
        assert_eq!(live.position, Vec2::new(3.0, 4.0));
        assert_eq!(live.rotation, 0.75);
        // No command was buffered in the immediate path.
        assert!(take_commands().is_empty(), "immediate path must not defer");

        clear_world_ptr();
    }

    // A test-local marker mirroring NodeDimension's wire codes, read back by an
    // installed dimension-lookup hook (avoids a dependency cycle on acacia-node).
    #[derive(Clone, Copy)]
    struct TestDim(u8);
    impl acacia_ecs::Component for TestDim {
        fn name() -> &'static str {
            "TestDim2D"
        }
    }

    fn fresh_marked_world(dim: u8) -> (World, FfiEntity) {
        clear_world_ptr();
        exit_deferred();
        let _ = take_commands();
        end_script_overlay();
        crate::node_guard::install_dimension_lookup(|world, entity| {
            if !world.is_alive(entity) {
                return None;
            }
            world.get_component::<TestDim>(entity).map(|d| d.0)
        });

        let mut world = World::new();
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        world.register_component::<TestDim>("TestDim2D");
        let e = world.spawn();
        world.add_component(e, TestDim(dim));
        (world, FfiEntity::from(e))
    }

    fn identity_2d() -> FfiTransform2D {
        FfiTransform2D {
            position: FfiVec2 { x: 1.0, y: 2.0 },
            rotation: 0.0,
            scale: FfiVec2 { x: 1.0, y: 1.0 },
        }
    }

    /// Immediate set_transform_2d on a general node is rejected and inserts nothing.
    #[test]
    fn immediate_set_transform_2d_on_general_node_is_rejected() {
        let (mut world, entity) = fresh_marked_world(crate::node_guard::DIMENSION_GENERAL);
        set_world_ptr(&mut world as *mut World);

        let t = identity_2d();
        let status = unsafe { acacia_entity_set_transform_2d(entity, &t) };
        assert_eq!(status, StatusCode::DimensionMismatch);

        clear_world_ptr();
        assert!(world
            .get_component::<LocalTransform2D>(acacia_core::Entity::from(entity))
            .is_none());
    }

    /// Immediate set_transform_2d on a 3D node is rejected (dimension disagrees).
    #[test]
    fn immediate_set_transform_2d_on_3d_node_is_rejected() {
        let (mut world, entity) = fresh_marked_world(crate::node_guard::DIMENSION_3D);
        set_world_ptr(&mut world as *mut World);

        let t = identity_2d();
        let status = unsafe { acacia_entity_set_transform_2d(entity, &t) };
        assert_eq!(status, StatusCode::DimensionMismatch);

        clear_world_ptr();
        assert!(world
            .get_component::<LocalTransform2D>(acacia_core::Entity::from(entity))
            .is_none());
    }

    /// A 2D-marked node still accepts a 2D transform insert.
    #[test]
    fn immediate_set_transform_2d_on_2d_node_is_allowed() {
        let (mut world, entity) = fresh_marked_world(crate::node_guard::DIMENSION_2D);
        set_world_ptr(&mut world as *mut World);

        let t = identity_2d();
        let status = unsafe { acacia_entity_set_transform_2d(entity, &t) };
        assert_eq!(status, StatusCode::Ok);

        clear_world_ptr();
        assert!(world
            .get_component::<LocalTransform2D>(acacia_core::Entity::from(entity))
            .is_some());
    }

    /// Deferred set_transform_2d on a general node is rejected and enqueues nothing.
    #[test]
    fn deferred_set_transform_2d_on_general_node_is_rejected() {
        let (mut world, entity) = fresh_marked_world(crate::node_guard::DIMENSION_GENERAL);
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        let t = identity_2d();
        let status = unsafe { acacia_entity_set_transform_2d(entity, &t) };
        assert_eq!(status, StatusCode::DimensionMismatch);

        end_script_overlay();
        exit_deferred();
        assert!(
            take_commands().is_empty(),
            "rejected write must not enqueue"
        );
        clear_world_ptr();
    }
}

#[cfg(test)]
mod world_space_read_your_writes_tests_2d {
    //! Read-your-writes for the WORLD-space 2D transform getters, the 2D analog
    //! of `world_space_read_your_writes_tests` in `ffi/transform3d.rs`. The local
    //! getters already merge the per-field 2D overlay (see the `tests` module
    //! above); these tests guard that a script's write to a world-space property
    //! is visible to a same-frame read of that property on the entity itself AND
    //! through the full ancestor chain: a same-frame write to any ANCESTOR
    //! (transform field or pending reparent) is reflected in a child's 2D world
    //! read, recomputed via the same `combine_2d` composition propagation uses.
    //! The 2D getters never even got the per-entity (35b7c177) fix, so both
    //! layers are covered here. The centerpiece is
    //! `flush_equivalence_golden_matches_propagation_2d`, which asserts same-frame
    //! overlaid reads equal the post-flush propagated globals.

    use super::*;
    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use crate::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
    };
    use acacia_ecs::hierarchy::{Children, Parent};
    use acacia_ecs::world::World;
    use glam::Vec2;
    use std::f32::consts::FRAC_PI_2;

    const EPS: f32 = 1e-5;

    fn fresh_world() -> World {
        clear_world_ptr();
        exit_deferred();
        let _ = take_commands();
        end_script_overlay();

        let mut world = World::new();
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        world
    }

    fn assert_vec2_eq(actual: Vec2, expected: Vec2, ctx: &str) {
        assert!(
            (actual.x - expected.x).abs() < EPS && (actual.y - expected.y).abs() < EPS,
            "{ctx}: expected {expected:?}, got {actual:?}",
        );
    }

    fn assert_f32_eq(actual: f32, expected: f32, ctx: &str) {
        assert!(
            (actual - expected).abs() < EPS,
            "{ctx}: expected {expected}, got {actual}",
        );
    }

    fn set_position(entity: FfiEntity, x: f32, y: f32) {
        let pos = FfiVec2 { x, y };
        let status = unsafe { acacia_entity_set_position_2d(entity, &pos) };
        assert_eq!(status, StatusCode::Ok);
    }

    fn set_transform_full(entity: FfiEntity, position: Vec2, rotation: f32, scale: Vec2) {
        let t = FfiTransform2D {
            position: FfiVec2 {
                x: position.x,
                y: position.y,
            },
            rotation,
            scale: FfiVec2 {
                x: scale.x,
                y: scale.y,
            },
        };
        let status = unsafe { acacia_entity_set_transform_2d(entity, &t) };
        assert_eq!(status, StatusCode::Ok);
    }

    fn set_parent(child: FfiEntity, parent: FfiEntity) {
        let status = crate::ffi::hierarchy::acacia_entity_set_parent(child, parent);
        assert_eq!(status, StatusCode::Ok);
    }

    fn remove_parent(child: FfiEntity) {
        let status = crate::ffi::hierarchy::acacia_entity_remove_parent(child);
        assert_eq!(status, StatusCode::Ok);
    }

    fn get_global_position(entity: FfiEntity) -> Vec2 {
        let mut out = FfiVec2 {
            x: f32::NAN,
            y: f32::NAN,
        };
        let status = unsafe { acacia_entity_get_global_position_2d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        Vec2::new(out.x, out.y)
    }

    fn get_global_rotation(entity: FfiEntity) -> f32 {
        let mut out = f32::NAN;
        let status = unsafe { acacia_entity_get_global_rotation_2d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    fn get_global_transform(entity: FfiEntity) -> (Vec2, f32, Vec2) {
        let mut out = FfiTransform2D {
            position: FfiVec2 {
                x: f32::NAN,
                y: f32::NAN,
            },
            rotation: f32::NAN,
            scale: FfiVec2 {
                x: f32::NAN,
                y: f32::NAN,
            },
        };
        let status = unsafe { acacia_entity_get_global_transform_2d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        (
            Vec2::new(out.position.x, out.position.y),
            out.rotation,
            Vec2::new(out.scale.x, out.scale.y),
        )
    }

    fn spawn_root(world: &mut World, local: LocalTransform2D) -> FfiEntity {
        let e = world.spawn();
        world.add_component(e, local);
        world.add_component(e, GlobalTransform2D::identity());
        FfiEntity::from(e)
    }

    /// Add `LocalTransform2D` + `GlobalTransform2D` to a fresh entity and parent
    /// it under `parent` (maintaining the `Children` list so propagation walks
    /// the subtree).
    fn spawn_under(
        world: &mut World,
        parent: acacia_core::Entity,
        local: LocalTransform2D,
    ) -> acacia_core::Entity {
        let e = world.spawn();
        world.add_component(e, local);
        world.add_component(e, GlobalTransform2D::identity());
        world.set_parent(e, parent);
        e
    }

    fn local_at(x: f32, y: f32) -> LocalTransform2D {
        LocalTransform2D {
            position: Vec2::new(x, y),
            rotation: 0.0,
            scale: Vec2::ONE,
        }
    }

    // ---- Layer 1: per-entity own same-frame world reads ----

    /// Own same-frame local write is reflected in the entity's world read (a root,
    /// so world == local). Covers position + rotation + scale via a full write.
    #[test]
    fn own_world_read_reflects_same_frame_write_2d() {
        let mut world = fresh_world();
        let e = spawn_root(&mut world, local_at(1.0, 2.0));
        world.propagate_transforms_2d();

        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // Position only first.
        set_position(e, 5.0, 6.0);
        assert_vec2_eq(
            get_global_position(e),
            Vec2::new(5.0, 6.0),
            "root world position reflects own same-frame position write",
        );

        // Full transform: position + rotation + scale.
        set_transform_full(e, Vec2::new(7.0, 8.0), FRAC_PI_2, Vec2::new(2.0, 3.0));
        let (p, r, s) = get_global_transform(e);
        assert_vec2_eq(
            p,
            Vec2::new(7.0, 8.0),
            "own world position after full write",
        );
        assert_f32_eq(r, FRAC_PI_2, "own world rotation after full write");
        assert_vec2_eq(s, Vec2::new(2.0, 3.0), "own world scale after full write");
        assert_f32_eq(
            get_global_rotation(e),
            FRAC_PI_2,
            "dedicated world-rotation getter agrees",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    // ---- Layer 2: cross-entity (ancestor) same-frame visibility ----

    /// THE HEADLINE: move a PARENT and read a CHILD's 2D world position the same
    /// frame -> the child reflects the parent's move through the ancestor walk.
    #[test]
    fn world_read_of_child_reflects_same_frame_parent_move_2d() {
        let mut world = fresh_world();
        let parent = world.spawn();
        world.add_component(parent, LocalTransform2D::identity());
        world.add_component(parent, GlobalTransform2D::identity());
        let child = spawn_under(&mut world, parent, LocalTransform2D::identity());
        world.propagate_transforms_2d();

        let parent_ffi = FfiEntity::from(parent);
        let child_ffi = FfiEntity::from(child);

        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // Move the PARENT this frame to (100, 0).
        set_position(parent_ffi, 100.0, 0.0);

        // The CHILD (untouched) now reads the world position it WILL have after
        // propagation: child local identity under parent at (100,0) -> (100,0).
        assert_vec2_eq(
            get_global_position(child_ffi),
            Vec2::new(100.0, 0.0),
            "child 2D world must reflect the same-frame parent move",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Grandparent chain (depth 3): a same-frame write at the TOP reaches the
    /// BOTTOM, and simultaneous writes at multiple levels compose correctly.
    #[test]
    fn grandparent_chain_multi_level_writes_compose_2d() {
        let mut world = fresh_world();
        let gp = world.spawn();
        world.add_component(gp, LocalTransform2D::identity());
        world.add_component(gp, GlobalTransform2D::identity());
        let parent = spawn_under(&mut world, gp, local_at(2.0, 0.0));
        let child = spawn_under(&mut world, parent, local_at(3.0, 0.0));
        world.propagate_transforms_2d();
        // Sanity: start-of-phase child world = 0 + 2 + 3 = 5.
        assert_vec2_eq(
            world
                .get_component::<GlobalTransform2D>(child)
                .unwrap()
                .position,
            Vec2::new(5.0, 0.0),
            "start-of-phase child world",
        );

        let gp_ffi = FfiEntity::from(gp);
        let parent_ffi = FfiEntity::from(parent);
        let child_ffi = FfiEntity::from(child);

        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // (a) Write only at the TOP: move grandparent to (10,0). Child reads
        // 10 + 2 + 3 = 15.
        set_position(gp_ffi, 10.0, 0.0);
        assert_vec2_eq(
            get_global_position(child_ffi),
            Vec2::new(15.0, 0.0),
            "grandparent move alone must reach the grandchild",
        );

        // (b) Add writes at parent and child: parent local -> (+5,0), child local
        // -> (+1,0). Child reads 10 + 5 + 1 = 16.
        set_position(parent_ffi, 5.0, 0.0);
        set_position(child_ffi, 1.0, 0.0);
        assert_vec2_eq(
            get_global_position(child_ffi),
            Vec2::new(16.0, 0.0),
            "multi-level writes must compose down the chain",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// FLUSH-EQUIVALENCE GOLDEN: a spread of local/world writes (translations,
    /// rotations, scales) across a small hierarchy. Same-frame overlaid world
    /// reads must EQUAL the post-flush propagated globals. The read-path uses the
    /// identical `combine_2d` math in the identical order, so agreement is exact
    /// bar the f32 noise of decomposing the same affine twice (EPS = 1e-5).
    #[test]
    fn flush_equivalence_golden_matches_propagation_2d() {
        let mut world = fresh_world();

        // Hierarchy: root -> a -> b, plus root -> c (sibling branch).
        let root = world.spawn();
        world.add_component(
            root,
            LocalTransform2D {
                position: Vec2::new(1.0, -2.0),
                rotation: 0.3,
                scale: Vec2::new(1.5, 1.5),
            },
        );
        world.add_component(root, GlobalTransform2D::identity());
        let a = spawn_under(
            &mut world,
            root,
            LocalTransform2D {
                position: Vec2::new(2.0, 0.0),
                rotation: 0.7,
                scale: Vec2::new(2.0, 1.0),
            },
        );
        let b = spawn_under(
            &mut world,
            a,
            LocalTransform2D {
                position: Vec2::new(0.0, 3.0),
                rotation: 0.4,
                scale: Vec2::new(1.0, 2.0),
            },
        );
        let c = spawn_under(
            &mut world,
            root,
            LocalTransform2D {
                position: Vec2::new(-1.0, 1.0),
                rotation: 0.0,
                scale: Vec2::ONE,
            },
        );
        world.propagate_transforms_2d();
        // NB: we deliberately do NOT clear change bits here. The flush path
        // mutates locals via add_component/get_component_mut, which do not set
        // dirty bits on an existing component, so propagation relies on the
        // spawn-time added bits (still live this frame) to recompute — exactly as
        // the production frame does (writes land before in-frame bits clear).

        let root_ffi = FfiEntity::from(root);
        let a_ffi = FfiEntity::from(a);
        let b_ffi = FfiEntity::from(b);
        let c_ffi = FfiEntity::from(c);

        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // A spread of writes across levels and kinds.
        // root: full transform write (translate + rotate + scale).
        set_transform_full(root_ffi, Vec2::new(5.0, 6.0), 1.1, Vec2::new(2.0, 2.0));
        // a: position only (local).
        set_position(a_ffi, -4.0, 2.0);
        // b: full transform (translation + rotation + scale).
        set_transform_full(b_ffi, Vec2::new(1.0, -1.0), 0.9, Vec2::new(0.5, 1.5));
        // c untouched (sibling): its world still changes because root moved.

        // Capture same-frame overlaid reads for every node.
        let nodes: Vec<(acacia_core::Entity, FfiEntity)> =
            vec![(root, root_ffi), (a, a_ffi), (b, b_ffi), (c, c_ffi)];
        let reads: Vec<(Vec2, f32, Vec2)> = nodes
            .iter()
            .map(|&(_, ffi)| get_global_transform(ffi))
            .collect();

        // Tear down the deferred scope, apply the writes, then propagate.
        end_script_overlay();
        exit_deferred();
        clear_world_ptr();
        crate::script_commands::flush_core_commands(&mut world);
        world.propagate_transforms_2d();

        for (i, &(entity, _)) in nodes.iter().enumerate() {
            let g = *world.get_component::<GlobalTransform2D>(entity).unwrap();
            let (rp, rr, rs) = reads[i];
            assert_vec2_eq(rp, g.position, "flush-equivalence position");
            assert_f32_eq(rr, g.rotation, "flush-equivalence rotation");
            assert_vec2_eq(rs, g.scale, "flush-equivalence scale");
        }
    }

    /// Pending reparent: reparent A under B via the overlay, move B, then read A's
    /// 2D world pose the SAME frame -> A composes under the NEW parent.
    #[test]
    fn pending_reparent_reads_under_new_parent_2d() {
        let mut world = fresh_world();
        // a starts as a root at (1,0); b is a root at origin.
        let a = world.spawn();
        world.add_component(a, local_at(1.0, 0.0));
        world.add_component(a, GlobalTransform2D::identity());
        let b = world.spawn();
        world.add_component(b, LocalTransform2D::identity());
        world.add_component(b, GlobalTransform2D::identity());
        world.propagate_transforms_2d();

        let a_ffi = FfiEntity::from(a);
        let b_ffi = FfiEntity::from(b);

        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // Reparent A under B (overlay), then move B to (50,0). A keeps its local
        // (1,0); under B at (50,0) its world is (51,0).
        set_parent(a_ffi, b_ffi);
        set_position(b_ffi, 50.0, 0.0);
        assert_vec2_eq(
            get_global_position(a_ffi),
            Vec2::new(51.0, 0.0),
            "A must compose under its NEW (pending) parent B's same-frame move",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Reparent-to-root: a child detached from its parent this frame reads its own
    /// local as world (no stale parent contribution).
    #[test]
    fn pending_reparent_to_root_drops_parent_contribution_2d() {
        let mut world = fresh_world();
        let parent = world.spawn();
        world.add_component(parent, local_at(100.0, 0.0));
        world.add_component(parent, GlobalTransform2D::identity());
        let child = spawn_under(&mut world, parent, local_at(5.0, 0.0));
        world.propagate_transforms_2d();
        // Sanity: child world = 105 under the parent.
        assert_vec2_eq(
            world
                .get_component::<GlobalTransform2D>(child)
                .unwrap()
                .position,
            Vec2::new(105.0, 0.0),
            "start-of-phase child world under parent",
        );

        let child_ffi = FfiEntity::from(child);

        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // Detach the child to root this frame: its local (5,0) becomes world.
        remove_parent(child_ffi);
        assert_vec2_eq(
            get_global_position(child_ffi),
            Vec2::new(5.0, 0.0),
            "detached child must read its local as world (parent dropped same-frame)",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Rotation + scale composition through an ancestor, per `combine_2d`'s
    /// semantics: a parent rotated +90deg with a child offset +1 on local X makes
    /// the child's world position rotate to (0,1) (+Y up), and a parent scale
    /// multiplies the child's world offset.
    #[test]
    fn rotation_and_scale_compose_through_ancestor_2d() {
        let mut world = fresh_world();
        let parent = world.spawn();
        world.add_component(parent, LocalTransform2D::identity());
        world.add_component(parent, GlobalTransform2D::identity());
        let child = spawn_under(&mut world, parent, local_at(1.0, 0.0));
        world.propagate_transforms_2d();

        let parent_ffi = FfiEntity::from(parent);
        let child_ffi = FfiEntity::from(child);

        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // Rotate the parent +90deg this frame. Child local +X -> world +Y.
        set_transform_full(parent_ffi, Vec2::ZERO, FRAC_PI_2, Vec2::ONE);
        assert_vec2_eq(
            get_global_position(child_ffi),
            Vec2::new(0.0, 1.0),
            "child world must rotate with the same-frame parent rotation (+Y up)",
        );
        // Child world rotation equals the parent rotation (child local identity).
        assert_f32_eq(
            get_global_rotation(child_ffi),
            FRAC_PI_2,
            "child world rotation must inherit the parent's same-frame rotation",
        );

        // Now scale the parent by 3 uniform: child world offset scales to 3.
        set_transform_full(parent_ffi, Vec2::ZERO, 0.0, Vec2::new(3.0, 3.0));
        assert_vec2_eq(
            get_global_position(child_ffi),
            Vec2::new(3.0, 0.0),
            "parent scale must multiply the child's world offset",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Fast-path guard: an entity the script did not touch reads its live global
    /// even when an UNRELATED entity (not an ancestor) has pending writes. The
    /// walk must not false-dirty a clean chain.
    #[test]
    fn unrelated_entity_writes_do_not_dirty_clean_chain_2d() {
        let mut world = fresh_world();
        let clean = spawn_root(&mut world, local_at(7.0, 8.0));
        let unrelated = spawn_root(&mut world, LocalTransform2D::identity());
        world.propagate_transforms_2d();

        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // Write to the UNRELATED root only.
        set_position(unrelated, 1000.0, 0.0);

        // The clean, unrelated entity must still read its live global.
        assert_vec2_eq(
            get_global_position(clean),
            Vec2::new(7.0, 8.0),
            "clean entity must read live global despite an unrelated pending write",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Cycle / dangling-parent robustness: a transient overlay-induced parent
    /// cycle (A -> B -> A) must not hang; the read falls back to the live global.
    #[test]
    fn overlay_parent_cycle_falls_back_to_live_2d() {
        let mut world = fresh_world();
        let a = spawn_root(&mut world, local_at(1.0, 0.0));
        let b = spawn_root(&mut world, local_at(2.0, 0.0));
        world.propagate_transforms_2d();
        let a_entity = acacia_core::Entity::from(a);
        let b_entity = acacia_core::Entity::from(b);

        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // Forge a cycle directly in the parent overlay: A's parent is B, B's is A.
        crate::script_commands::overlay_record_parent(a_entity, Some(b_entity));
        crate::script_commands::overlay_record_parent(b_entity, Some(a_entity));

        // Must terminate (visited guard) and fall back to the live global.
        assert_vec2_eq(
            get_global_position(a),
            Vec2::new(1.0, 0.0),
            "cycle must fall back to A's live global, not hang",
        );
        assert_vec2_eq(
            get_global_position(b),
            Vec2::new(2.0, 0.0),
            "cycle must fall back to B's live global, not hang",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Non-deferred (editor) path is byte-identical: the world getters return the
    /// live `GlobalTransform2D` with no overlay involvement.
    #[test]
    fn non_deferred_world_reads_use_live_global_2d() {
        let mut world = fresh_world();
        let parent = world.spawn();
        world.add_component(parent, local_at(10.0, 0.0));
        world.add_component(parent, GlobalTransform2D::identity());
        let child = spawn_under(&mut world, parent, local_at(5.0, 0.0));
        world.propagate_transforms_2d();
        let live = *world.get_component::<GlobalTransform2D>(child).unwrap();

        set_world_ptr(&mut world as *mut World);
        // Deferred is OFF.
        assert_vec2_eq(
            get_global_position(FfiEntity::from(child)),
            live.position,
            "non-deferred world read must return the live global",
        );

        clear_world_ptr();
    }
}
