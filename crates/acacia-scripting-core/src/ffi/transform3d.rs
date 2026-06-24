use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
use acacia_ecs::world::World;

use crate::error_buffer::set_last_error;
use crate::ffi::{access, world_ptr::with_world};
use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiQuat, FfiTransform3D, FfiVec3};

/// Upper bound on the ancestor walk. The chain is normally a handful of nodes;
/// this only exists so a transient overlay-induced cycle or a pathologically
/// deep hierarchy stops the overlay recompute instead of looping forever. It is
/// generous relative to any real scene hierarchy.
const MAX_ANCESTOR_WALK: usize = 4096;

/// Resolve `entity`'s parent for the same-frame read-through: a pending reparent
/// (parent overlay) wins over the live `Parent` component. Mirrors
/// `acacia_entity_get_parent`'s precedence so the walk follows the hierarchy the
/// frame's writes are building, not the start-of-phase one.
#[inline]
fn overlaid_parent(world: &World, entity: acacia_core::Entity) -> Option<acacia_core::Entity> {
    crate::script_commands::overlay_get_parent(entity).unwrap_or_else(|| {
        world
            .get_component::<acacia_ecs::hierarchy::Parent>(entity)
            .map(|p| p.0)
    })
}

/// `true` when `entity` carries any pending transform or parent overlay this
/// frame — i.e. a same-frame script write that propagation has not yet applied.
#[inline]
fn entity_is_overlay_dirty(entity: acacia_core::Entity) -> bool {
    crate::script_commands::overlay_get(entity).is_some()
        || crate::script_commands::overlay_get_parent(entity).is_some()
}

/// The overlaid local transform of `entity`: overlay fields merged over the live
/// `LocalTransform3D` (or identity if the entity somehow lacks a live local).
#[inline]
fn overlaid_local(world: &World, entity: acacia_core::Entity) -> LocalTransform3D {
    let mut local = world
        .get_component::<LocalTransform3D>(entity)
        .copied()
        .unwrap_or_else(LocalTransform3D::identity);
    if let Some(pending) = crate::script_commands::overlay_get(entity) {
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

/// Read-through world transform for the global-space getters.
///
/// During deferred dispatch a script's writes are recorded in the local
/// transform overlay (see [`acacia_entity_set_position_3d`] /
/// [`acacia_entity_set_transform_3d`]) and the parent overlay (pending
/// reparents). The world-space getters (`GlobalTransform3D`) are otherwise only
/// refreshed by transform propagation, which runs in a later phase, so without
/// this they would return the start-of-phase (stale) world value within the
/// same frame.
///
/// This recomputes `entity`'s world transform so it reflects every same-frame
/// overlay write on `entity` AND on every ancestor of `entity` — transform field
/// writes and pending reparents alike — exactly as propagation will at flush:
///
/// 1. Walk up from `entity` using overlay-parent-then-live-parent at each step
///    (a pending reparent changes the chain itself), recording the chain.
/// 2. Find the HIGHEST ancestor in the chain carrying any pending transform or
///    parent overlay. Above it, the live `GlobalTransform3D` is valid (nothing
///    was script-written there this frame).
/// 3. Take that ancestor's parent's live global as the base (identity for a
///    root), then recombine downward through each chain entity's overlaid local
///    via [`GlobalTransform3D::combined_with_local`] — the same affine
///    composition, in the same order, that propagation uses. Same-frame reads
///    therefore agree bit-for-bit with the post-flush propagated globals.
///
/// Fast paths: the getters skip this entirely when the overlay holds no pending
/// transform/parent writes at all (see
/// [`crate::script_commands::transform_or_parent_overlay_is_empty`]); and this
/// returns `None` when the walk finds no dirty ancestor and `entity` itself is
/// clean, so an untouched entity in a frame that wrote elsewhere still reads its
/// live global directly.
///
/// Robustness: the walk is bounded by [`MAX_ANCESTOR_WALK`] and a visited check,
/// so a transient overlay-induced cycle or dangling parent stops the overlay
/// recompute instead of hanging. A missing live `GlobalTransform3D` on `entity`
/// preserves the caller's `ComponentNotFound` semantics; a missing global on the
/// base ancestor's parent uses identity, matching propagation's missing-parent
/// guard.
///
/// Returns `None` when not in deferred mode, when neither `entity` nor any
/// ancestor is overlay-dirty, or when `entity` has no live `GlobalTransform3D`.
fn overlaid_global_transform_3d(
    world: &World,
    entity: acacia_core::Entity,
) -> Option<GlobalTransform3D> {
    if !crate::script_commands::is_deferred() {
        return None;
    }
    // Hot path: a frame with no pending transform/parent writes anywhere cannot
    // have a dirty ancestor, so skip the walk and let the caller read the live
    // global. Two cheap thread-local emptiness checks.
    if crate::script_commands::transform_or_parent_overlay_is_empty() {
        return None;
    }
    // The read-through only overlays a *live* component; if the entity has no
    // GlobalTransform3D the caller reports ComponentNotFound, unchanged.
    world.get_component::<GlobalTransform3D>(entity)?;

    // Walk up the (overlay-aware) ancestor chain, recording it top-to-bottom is
    // easier as bottom-to-top then reverse. Track the index of the HIGHEST
    // overlay-dirty entity; everything strictly above it has a valid live
    // global. A visited set + depth cap bound transient cycles/dangling parents.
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
        if entity_is_overlay_dirty(e) {
            highest_dirty = Some(chain.len());
        }
        chain.push(e);
        cursor = overlaid_parent(world, e);
    }

    // No dirty entity anywhere on the chain (including `entity` itself): the live
    // global is already correct, so let the caller read it directly.
    let highest_dirty = highest_dirty?;

    // `chain` is bottom (`entity`, index 0) to top (root, last). The base is the
    // live global of the highest-dirty ancestor's PARENT; everything from that
    // parent upward is clean this frame, so its live global is authoritative.
    // Identity when the highest-dirty entity is itself a root.
    let base = match overlaid_parent(world, chain[highest_dirty]) {
        Some(p) => world
            .get_component::<GlobalTransform3D>(p)
            .copied()
            .unwrap_or_else(GlobalTransform3D::identity),
        None => GlobalTransform3D::identity(),
    };

    // Recombine downward from the highest-dirty ancestor to `entity` (index 0),
    // overlaying each entity's local — exactly the order and math propagation
    // applies, so the same-frame read matches the next-frame propagated value.
    let mut global = base;
    for &e in chain[..=highest_dirty].iter().rev() {
        global = global.combined_with_local(&overlaid_local(world, e));
    }
    Some(global)
}

/// Copy the entity's `LocalTransform3D` into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiTransform3D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_transform_3d(
    entity: FfiEntity,
    out: *mut FfiTransform3D,
) -> StatusCode {
    tracing::trace!("acacia_entity_get_transform_3d called entity={:?}", entity);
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
        match world.get_component::<LocalTransform3D>(e) {
            Some(lt) => {
                let mut lt = *lt;
                // Read-through overlay: during deferred dispatch, return this
                // script's own pending writes merged field-wise over the live
                // component so it observes its own writes.
                if crate::script_commands::is_deferred() {
                    if let Some(pending) = crate::script_commands::overlay_get(e) {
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
                unsafe { *out = FfiTransform3D::from(lt) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no LocalTransform3D");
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

/// Overwrite the entity's `LocalTransform3D` with the value at `transform`.
/// If the entity does not have a `LocalTransform3D`, one is added.
///
/// # Safety
///
/// `transform` must point to a valid, readable `FfiTransform3D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_transform_3d(
    entity: FfiEntity,
    transform: *const FfiTransform3D,
) -> StatusCode {
    tracing::trace!("acacia_entity_set_transform_3d called entity={:?}", entity);
    if transform.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let e = acacia_core::Entity::from(entity);

    // The dimension marker is authoritative: refuse to insert a 3D transform
    // onto a general or 2D node. A node entity that already owns a matching
    // transform is unaffected (a mutate-in-place, not an insert).
    if let Some(status) = access::guard_transform_insert(e, crate::node_guard::DIMENSION_3D) {
        return status;
    }

    if crate::script_commands::is_deferred() {
        let ffi_t = unsafe { *transform };
        crate::script_commands::overlay_record_transform(e, ffi_t);
        access::enqueue(crate::script_commands::CoreCommand::SetTransform {
            entity: e,
            transform: ffi_t,
        });
        return StatusCode::Ok;
    }

    let ffi_t = unsafe { *transform };
    match access::insert_component(e, LocalTransform3D::from(ffi_t)) {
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

/// Overwrite a batch of entities' `LocalTransform3D` components.
///
/// Each item follows [`acacia_entity_set_transform_3d`] semantics, including
/// deferred read-through overlay recording and node-dimension guards. When
/// `statuses` is non-null, it receives one status per item. The return value is
/// `Ok` only when every item succeeds; otherwise it is the first failing item
/// status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `transforms` must point to `count` readable
/// `FfiTransform3D` values. `statuses`, when non-null, must point to `count`
/// writable `StatusCode` values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_transform_3d_batch(
    entities: *const FfiEntity,
    transforms: *const FfiTransform3D,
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
        let status = unsafe { acacia_entity_set_transform_3d(entity, transform) };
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

/// Copy the entity's position (from its `LocalTransform3D`) into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec3`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_position_3d(
    entity: FfiEntity,
    out: *mut FfiVec3,
) -> StatusCode {
    tracing::trace!("acacia_entity_get_position_3d called entity={:?}", entity);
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
        match world.get_component::<LocalTransform3D>(e) {
            Some(lt) => {
                let mut position = lt.position;
                // Read-through overlay: return this script's own pending
                // position write during deferred dispatch.
                if crate::script_commands::is_deferred() {
                    if let Some(pending) = crate::script_commands::overlay_get(e) {
                        if let Some(p) = pending.position {
                            position = p;
                        }
                    }
                }
                unsafe { *out = FfiVec3::from(position) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no LocalTransform3D");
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

/// Set only the position field of the entity's `LocalTransform3D`.
/// The entity must already have a `LocalTransform3D` component.
///
/// # Safety
///
/// `position` must point to a valid, readable `FfiVec3`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_position_3d(
    entity: FfiEntity,
    position: *const FfiVec3,
) -> StatusCode {
    tracing::trace!("acacia_entity_set_position_3d called entity={:?}", entity);
    if position.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    if crate::script_commands::is_deferred() {
        let pos = unsafe { *position };
        let e = acacia_core::Entity::from(entity);
        crate::script_commands::overlay_record_position(e, glam::Vec3::new(pos.x, pos.y, pos.z));
        access::enqueue(crate::script_commands::CoreCommand::SetPosition {
            entity: e,
            position: [pos.x, pos.y, pos.z],
        });
        return StatusCode::Ok;
    }

    let e = acacia_core::Entity::from(entity);
    let pos: glam::Vec3 = unsafe { (*position).into() };
    match access::write_component::<LocalTransform3D, _>(e, |lt| {
        lt.position = pos;
    }) {
        Ok(()) => StatusCode::Ok,
        Err(StatusCode::EntityDead) => {
            set_last_error("entity is not alive");
            StatusCode::EntityDead
        }
        Err(StatusCode::ComponentNotFound) => {
            set_last_error("entity has no LocalTransform3D");
            StatusCode::ComponentNotFound
        }
        Err(StatusCode::InternalError) => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
        Err(status) => status,
    }
}

/// Copy local 3D positions for a batch of entities.
///
/// Each item follows [`acacia_entity_get_position_3d`] semantics. When
/// `statuses` is non-null, it receives one status per item. Failed items leave
/// the corresponding output position unchanged. The return value is `Ok` only
/// when every item succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable `FfiVec3`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_position_3d_batch(
    entities: *const FfiEntity,
    out: *mut FfiVec3,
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
        let status = unsafe { acacia_entity_get_position_3d(entity, out_position) };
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

/// Set local 3D positions for a batch of entities.
///
/// Each item follows [`acacia_entity_set_position_3d`] semantics, including
/// deferred read-through overlay recording. When `statuses` is non-null, it
/// receives one status per item. The return value is `Ok` only when every item
/// succeeds; otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `positions` must point to `count` readable `FfiVec3`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_position_3d_batch(
    entities: *const FfiEntity,
    positions: *const FfiVec3,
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
        let status = unsafe { acacia_entity_set_position_3d(entity, position) };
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

/// Copy the entity's `GlobalTransform3D` into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiTransform3D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_global_transform_3d(
    entity: FfiEntity,
    out: *mut FfiTransform3D,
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
        if let Some(gt) = overlaid_global_transform_3d(world, e) {
            unsafe {
                *out = FfiTransform3D {
                    position: FfiVec3::from(gt.position),
                    rotation: FfiQuat::from(gt.rotation),
                    scale: FfiVec3::from(gt.scale),
                }
            };
            return StatusCode::Ok;
        }
        match world.get_component::<GlobalTransform3D>(e) {
            Some(gt) => {
                unsafe {
                    *out = FfiTransform3D {
                        position: FfiVec3::from(gt.position),
                        rotation: FfiQuat::from(gt.rotation),
                        scale: FfiVec3::from(gt.scale),
                    }
                };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no GlobalTransform3D");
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

/// Copy a batch of entities' `GlobalTransform3D` values.
///
/// Each item follows [`acacia_entity_get_global_transform_3d`] semantics,
/// including deferred global read-through. When `statuses` is non-null, it
/// receives one status per item. Failed items leave the corresponding output
/// transform unchanged. The return value is `Ok` only when every item succeeds;
/// otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable
/// `FfiTransform3D` values. `statuses`, when non-null, must point to `count`
/// writable `StatusCode` values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_global_transform_3d_batch(
    entities: *const FfiEntity,
    out: *mut FfiTransform3D,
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
        let status = unsafe { acacia_entity_get_global_transform_3d(entity, out_transform) };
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

/// Copy the entity's world-space position (from its `GlobalTransform3D`) into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec3`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_global_position_3d(
    entity: FfiEntity,
    out: *mut FfiVec3,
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
        if let Some(gt) = overlaid_global_transform_3d(world, e) {
            unsafe { *out = FfiVec3::from(gt.position) };
            return StatusCode::Ok;
        }
        match world.get_component::<GlobalTransform3D>(e) {
            Some(gt) => {
                unsafe { *out = FfiVec3::from(gt.position) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no GlobalTransform3D");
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

/// Copy the entity's world-space rotation (from its `GlobalTransform3D`) into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiQuat`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_global_rotation_3d(
    entity: FfiEntity,
    out: *mut FfiQuat,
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
        if let Some(gt) = overlaid_global_transform_3d(world, e) {
            unsafe { *out = FfiQuat::from(gt.rotation) };
            return StatusCode::Ok;
        }
        match world.get_component::<GlobalTransform3D>(e) {
            Some(gt) => {
                unsafe { *out = FfiQuat::from(gt.rotation) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no GlobalTransform3D");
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

/// Copy world-space 3D positions for a batch of entities.
///
/// Each item follows [`acacia_entity_get_global_position_3d`] semantics,
/// including deferred global read-through. When `statuses` is non-null, it
/// receives one status per item. Failed items leave the corresponding output
/// position unchanged. The return value is `Ok` only when every item succeeds;
/// otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable `FfiVec3`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_global_position_3d_batch(
    entities: *const FfiEntity,
    out: *mut FfiVec3,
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
        let status = unsafe { acacia_entity_get_global_position_3d(entity, out_position) };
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

/// Copy world-space 3D rotations for a batch of entities.
///
/// Each item follows [`acacia_entity_get_global_rotation_3d`] semantics,
/// including deferred global read-through. When `statuses` is non-null, it
/// receives one status per item. Failed items leave the corresponding output
/// rotation unchanged. The return value is `Ok` only when every item succeeds;
/// otherwise it is the first failing item status.
///
/// # Safety
///
/// If `count` is greater than zero, `entities` must point to `count` readable
/// `FfiEntity` values and `out` must point to `count` writable `FfiQuat`
/// values. `statuses`, when non-null, must point to `count` writable
/// `StatusCode` values.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_global_rotation_3d_batch(
    entities: *const FfiEntity,
    out: *mut FfiQuat,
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
        let status = unsafe { acacia_entity_get_global_rotation_3d(entity, out_rotation) };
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
    use glam::{Quat, Vec3};

    /// Reset all thread-local dispatch state and build a world with a single
    /// entity that owns an identity `LocalTransform3D`.
    fn setup() -> (World, FfiEntity) {
        clear_world_ptr();
        exit_deferred();
        let _ = take_commands();
        end_script_overlay();

        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        let entity = world.spawn();
        world.add_component(
            entity,
            LocalTransform3D {
                position: Vec3::new(0.0, 0.0, 0.0),
                rotation: Quat::from_rotation_z(1.0),
                scale: Vec3::new(2.0, 3.0, 4.0),
            },
        );
        (world, FfiEntity::from(entity))
    }

    fn get_position(entity: FfiEntity) -> FfiVec3 {
        let mut out = FfiVec3 {
            x: f32::NAN,
            y: f32::NAN,
            z: f32::NAN,
        };
        let status = unsafe { acacia_entity_get_position_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    fn get_transform(entity: FfiEntity) -> FfiTransform3D {
        let mut out = FfiTransform3D {
            position: FfiVec3 {
                x: f32::NAN,
                y: f32::NAN,
                z: f32::NAN,
            },
            rotation: FfiQuat {
                x: f32::NAN,
                y: f32::NAN,
                z: f32::NAN,
                w: f32::NAN,
            },
            scale: FfiVec3 {
                x: f32::NAN,
                y: f32::NAN,
                z: f32::NAN,
            },
        };
        let status = unsafe { acacia_entity_get_transform_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        out
    }

    fn set_position(entity: FfiEntity, x: f32, y: f32, z: f32) {
        let pos = FfiVec3 { x, y, z };
        let status = unsafe { acacia_entity_set_position_3d(entity, &pos) };
        assert_eq!(status, StatusCode::Ok);
    }

    fn sample_transform(x: f32, y: f32, z: f32) -> FfiTransform3D {
        FfiTransform3D {
            position: FfiVec3 { x, y, z },
            rotation: FfiQuat {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            scale: FfiVec3 {
                x: 3.0,
                y: 4.0,
                z: 5.0,
            },
        }
    }

    #[test]
    fn set_transform_3d_batch_deferred_reads_through_and_flushes() {
        let (mut world, entity) = setup();
        let e = acacia_core::Entity::from(entity);
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        let entities = [entity];
        let transforms = [sample_transform(8.0, 9.0, 10.0)];
        let mut statuses = [StatusCode::InternalError];
        let status = unsafe {
            acacia_entity_set_transform_3d_batch(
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
            world.get_component::<LocalTransform3D>(e).unwrap().position,
            Vec3::ZERO,
            "deferred batch write must not touch the live world before flush"
        );

        end_script_overlay();
        clear_world_ptr();
        exit_deferred();
        crate::script_commands::flush_core_commands(&mut world);

        let live = world.get_component::<LocalTransform3D>(e).unwrap();
        assert_eq!(live.position, Vec3::new(8.0, 9.0, 10.0));
        assert_eq!(live.scale, Vec3::new(3.0, 4.0, 5.0));
    }

    #[test]
    fn get_global_transform_3d_batch_reports_partial_statuses() {
        let (mut world, entity) = setup();
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        let e = acacia_core::Entity::from(entity);
        let missing_global = world.spawn();
        world.add_component(
            e,
            GlobalTransform3D {
                position: Vec3::new(11.0, 12.0, 13.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::new(2.0, 2.0, 2.0),
            },
        );
        set_world_ptr(&mut world as *mut World);

        let entities = [entity, FfiEntity::from(missing_global)];
        let sentinel = sample_transform(f32::NAN, f32::NAN, f32::NAN);
        let mut out = [sentinel, sentinel];
        let mut statuses = [StatusCode::Ok, StatusCode::Ok];
        let status = unsafe {
            acacia_entity_get_global_transform_3d_batch(
                entities.as_ptr(),
                out.as_mut_ptr(),
                statuses.as_mut_ptr(),
                entities.len(),
            )
        };

        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!(statuses[0], StatusCode::Ok);
        assert_eq!(statuses[1], StatusCode::ComponentNotFound);
        assert_eq!(
            out[0].position,
            FfiVec3 {
                x: 11.0,
                y: 12.0,
                z: 13.0
            }
        );
        assert!(
            out[1].position.x.is_nan(),
            "failed item must leave the corresponding output unchanged"
        );

        clear_world_ptr();
    }

    #[test]
    fn set_position_3d_batch_deferred_reads_through_and_flushes() {
        let (mut world, entity) = setup();
        let e = acacia_core::Entity::from(entity);
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        let entities = [entity];
        let positions = [FfiVec3 {
            x: 14.0,
            y: 15.0,
            z: 16.0,
        }];
        let mut statuses = [StatusCode::InternalError];
        let status = unsafe {
            acacia_entity_set_position_3d_batch(
                entities.as_ptr(),
                positions.as_ptr(),
                statuses.as_mut_ptr(),
                entities.len(),
            )
        };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(statuses, [StatusCode::Ok]);
        assert_eq!(get_position(entity), positions[0]);
        assert_eq!(
            world.get_component::<LocalTransform3D>(e).unwrap().position,
            Vec3::ZERO,
            "deferred batch write must not touch the live world before flush"
        );

        end_script_overlay();
        clear_world_ptr();
        exit_deferred();
        crate::script_commands::flush_core_commands(&mut world);

        let live = world.get_component::<LocalTransform3D>(e).unwrap();
        assert_eq!(live.position, Vec3::new(14.0, 15.0, 16.0));
        assert_eq!(
            live.scale,
            Vec3::new(2.0, 3.0, 4.0),
            "position-only batch writes must preserve other fields"
        );
    }

    #[test]
    fn get_position_3d_batch_reports_partial_statuses() {
        let (mut world, entity) = setup();
        let missing_local = world.spawn();
        set_world_ptr(&mut world as *mut World);

        let entities = [entity, FfiEntity::from(missing_local)];
        let sentinel = FfiVec3 {
            x: f32::NAN,
            y: f32::NAN,
            z: f32::NAN,
        };
        let mut out = [sentinel, sentinel];
        let mut statuses = [StatusCode::Ok, StatusCode::Ok];
        let status = unsafe {
            acacia_entity_get_position_3d_batch(
                entities.as_ptr(),
                out.as_mut_ptr(),
                statuses.as_mut_ptr(),
                entities.len(),
            )
        };

        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!(statuses[0], StatusCode::Ok);
        assert_eq!(statuses[1], StatusCode::ComponentNotFound);
        assert_eq!(
            out[0],
            FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0
            }
        );
        assert!(
            out[1].x.is_nan(),
            "failed item must leave the corresponding output unchanged"
        );

        clear_world_ptr();
    }

    #[test]
    fn get_global_position_and_rotation_3d_batches_report_partial_statuses() {
        let (mut world, entity) = setup();
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        let e = acacia_core::Entity::from(entity);
        let missing_global = world.spawn();
        world.add_component(
            e,
            GlobalTransform3D {
                position: Vec3::new(21.0, 22.0, 23.0),
                rotation: Quat::from_rotation_y(0.75),
                scale: Vec3::ONE,
            },
        );
        set_world_ptr(&mut world as *mut World);

        let entities = [entity, FfiEntity::from(missing_global)];
        let sentinel_position = FfiVec3 {
            x: f32::NAN,
            y: f32::NAN,
            z: f32::NAN,
        };
        let sentinel_rotation = FfiQuat {
            x: f32::NAN,
            y: f32::NAN,
            z: f32::NAN,
            w: f32::NAN,
        };
        let mut positions = [sentinel_position, sentinel_position];
        let mut rotations = [sentinel_rotation, sentinel_rotation];
        let mut position_statuses = [StatusCode::Ok, StatusCode::Ok];
        let mut rotation_statuses = [StatusCode::Ok, StatusCode::Ok];

        let position_status = unsafe {
            acacia_entity_get_global_position_3d_batch(
                entities.as_ptr(),
                positions.as_mut_ptr(),
                position_statuses.as_mut_ptr(),
                entities.len(),
            )
        };
        let rotation_status = unsafe {
            acacia_entity_get_global_rotation_3d_batch(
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
        assert_eq!(
            positions[0],
            FfiVec3 {
                x: 21.0,
                y: 22.0,
                z: 23.0
            }
        );
        assert_eq!(Quat::from(rotations[0]), Quat::from_rotation_y(0.75));
        assert!(
            positions[1].x.is_nan() && rotations[1].x.is_nan(),
            "failed items must leave outputs unchanged"
        );

        clear_world_ptr();
    }

    /// Read-your-writes: in deferred mode, set_position then get_position
    /// returns the freshly written value within the same overlay scope.
    #[test]
    fn deferred_read_your_writes_position() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        set_position(entity, 5.0, 6.0, 7.0);
        let pos = get_position(entity);

        assert_eq!(
            pos,
            FfiVec3 {
                x: 5.0,
                y: 6.0,
                z: 7.0
            }
        );

        // The live world is still untouched (write was only deferred + overlaid).
        let live = world
            .get_component::<LocalTransform3D>(acacia_core::Entity::from(entity))
            .unwrap();
        assert_eq!(live.position, Vec3::ZERO, "live world must not be mutated");

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Move-then-clamp: a read of the just-written value drives a conditional
    /// second write, and the final read composes both writes within one scope.
    #[test]
    fn deferred_move_then_clamp_composes() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // Move far past a clamp ceiling of 10.0 on x.
        set_position(entity, 42.0, 1.0, 2.0);
        let moved = get_position(entity);
        if moved.x > 10.0 {
            set_position(entity, 10.0, moved.y, moved.z);
        }
        let clamped = get_position(entity);

        assert_eq!(
            clamped,
            FfiVec3 {
                x: 10.0,
                y: 1.0,
                z: 2.0
            }
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Field merge: writing only position must leave rotation/scale reads
    /// returning the LIVE values, not defaults.
    #[test]
    fn deferred_position_write_merges_over_live_transform() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        set_position(entity, 9.0, 9.0, 9.0);
        let t = get_transform(entity);

        assert_eq!(
            t.position,
            FfiVec3 {
                x: 9.0,
                y: 9.0,
                z: 9.0
            },
            "pending position must read through"
        );
        assert_eq!(
            Quat::from(t.rotation),
            Quat::from_rotation_z(1.0),
            "rotation must come from live component"
        );
        assert_eq!(
            Vec3::from(t.scale),
            Vec3::new(2.0, 3.0, 4.0),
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
    fn deferred_cross_script_sees_snapshot_not_other_scripts_write() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();

        // Script A scope: write and observe its own value.
        begin_script_overlay();
        set_position(entity, 100.0, 0.0, 0.0);
        assert_eq!(get_position(entity).x, 100.0, "A sees its own write");
        end_script_overlay();

        // Script B scope: must see the live snapshot (0,0,0), not A's write.
        begin_script_overlay();
        let b_pos = get_position(entity);
        assert_eq!(
            b_pos,
            FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0
            },
            "B must see the start-of-phase snapshot, not A's pending write"
        );
        end_script_overlay();

        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Cross-phase visibility: a deferred position write is NOT live during the
    /// dispatch scope, but after `flush_core_commands` the live world reflects
    /// it (simulating the next phase observing the write). The overlay is also
    /// cleared once the script scope ends, so no pending write survives.
    #[test]
    fn deferred_write_becomes_live_after_flush() {
        let (mut world, entity) = setup();
        let e = acacia_core::Entity::from(entity);
        set_world_ptr(&mut world as *mut World);
        enter_deferred();

        // Dispatch scope: write is deferred + overlaid, not applied to the world.
        begin_script_overlay();
        set_position(entity, 5.0, 6.0, 7.0);
        end_script_overlay();

        // Overlay is cleared at scope end; the live world is still untouched.
        assert!(
            crate::script_commands::overlay_get(e).is_none(),
            "overlay must be cleared after the script scope"
        );
        let before = world.get_component::<LocalTransform3D>(e).unwrap();
        assert_eq!(
            before.position,
            Vec3::ZERO,
            "live world must not be mutated before flush"
        );

        // The world pointer must be released before flush takes &mut world.
        clear_world_ptr();
        exit_deferred();

        // Phase-boundary flush applies the buffered write to the live world.
        crate::script_commands::flush_core_commands(&mut world);

        let after = world.get_component::<LocalTransform3D>(e).unwrap();
        assert_eq!(
            after.position,
            Vec3::new(5.0, 6.0, 7.0),
            "next phase must observe the flushed write"
        );
        // Other fields are preserved by the SetPosition flush.
        assert_eq!(
            after.scale,
            Vec3::new(2.0, 3.0, 4.0),
            "scale must be unchanged by a position-only write"
        );
    }

    /// Order-independence / determinism: two scripts run in one phase. Script A
    /// writes its own entity's position and reads B's; script B writes its own
    /// and reads A's. Each must see the OTHER at the start-of-phase snapshot
    /// (never the other's pending write), and after the phase flush BOTH writes
    /// are live. Running the scopes in the opposite order yields the identical
    /// final state, proving the result is independent of dispatch order.
    #[test]
    fn deferred_two_scripts_order_independent() {
        // Build a world with two entities, each starting at a distinct position.
        fn setup_two() -> (World, FfiEntity, FfiEntity) {
            clear_world_ptr();
            exit_deferred();
            let _ = take_commands();
            end_script_overlay();

            let mut world = World::new();
            world.register_component::<LocalTransform3D>("LocalTransform3D");
            let a = world.spawn();
            world.add_component(
                a,
                LocalTransform3D {
                    position: Vec3::new(1.0, 0.0, 0.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            );
            let b = world.spawn();
            world.add_component(
                b,
                LocalTransform3D {
                    position: Vec3::new(2.0, 0.0, 0.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            );
            (world, FfiEntity::from(a), FfiEntity::from(b))
        }

        // Script A: write own (a) position, then observe the other (b).
        // Returns what A read for b's x.
        fn run_script_a(a: FfiEntity, b: FfiEntity) -> f32 {
            begin_script_overlay();
            set_position(a, 10.0, 0.0, 0.0);
            let seen_b = get_position(b).x;
            end_script_overlay();
            seen_b
        }

        // Script B: write own (b) position, then observe the other (a).
        // Returns what B read for a's x.
        fn run_script_b(a: FfiEntity, b: FfiEntity) -> f32 {
            begin_script_overlay();
            set_position(b, 20.0, 0.0, 0.0);
            let seen_a = get_position(a).x;
            end_script_overlay();
            seen_a
        }

        fn live_x(world: &World, entity: FfiEntity) -> f32 {
            world
                .get_component::<LocalTransform3D>(acacia_core::Entity::from(entity))
                .unwrap()
                .position
                .x
        }

        // --- Ordering 1: A then B ---
        let (mut world, a, b) = setup_two();
        set_world_ptr(&mut world as *mut World);
        enter_deferred();

        let a_saw_b = run_script_a(a, b);
        let b_saw_a = run_script_b(a, b);

        assert_eq!(
            a_saw_b, 2.0,
            "A must read B's start-of-phase value, not B's pending write"
        );
        assert_eq!(
            b_saw_a, 1.0,
            "B must read A's start-of-phase value, not A's pending write"
        );

        clear_world_ptr();
        exit_deferred();
        crate::script_commands::flush_core_commands(&mut world);

        assert_eq!(
            live_x(&world, a),
            10.0,
            "A's write must be live after flush"
        );
        assert_eq!(
            live_x(&world, b),
            20.0,
            "B's write must be live after flush"
        );

        // --- Ordering 2: B then A (symmetric) ---
        let (mut world2, a2, b2) = setup_two();
        set_world_ptr(&mut world2 as *mut World);
        enter_deferred();

        let b_saw_a2 = run_script_b(a2, b2);
        let a_saw_b2 = run_script_a(a2, b2);

        assert_eq!(
            b_saw_a2, 1.0,
            "B must still read A's start-of-phase value regardless of order"
        );
        assert_eq!(
            a_saw_b2, 2.0,
            "A must still read B's start-of-phase value regardless of order"
        );

        clear_world_ptr();
        exit_deferred();
        crate::script_commands::flush_core_commands(&mut world2);

        // Final state is identical to ordering 1: dispatch order does not matter.
        assert_eq!(
            live_x(&world2, a2),
            10.0,
            "final A state must be order-independent"
        );
        assert_eq!(
            live_x(&world2, b2),
            20.0,
            "final B state must be order-independent"
        );
    }

    /// Non-deferred (editor) path is unchanged: set writes the live world
    /// immediately and get reflects it without any overlay.
    #[test]
    fn non_deferred_writes_are_immediate() {
        let (mut world, entity) = setup();
        set_world_ptr(&mut world as *mut World);
        // Deferred is OFF (editor path).

        set_position(entity, 3.0, 4.0, 5.0);
        let pos = get_position(entity);
        assert_eq!(
            pos,
            FfiVec3 {
                x: 3.0,
                y: 4.0,
                z: 5.0
            }
        );

        // Live world reflects the write immediately.
        let live = world
            .get_component::<LocalTransform3D>(acacia_core::Entity::from(entity))
            .unwrap();
        assert_eq!(live.position, Vec3::new(3.0, 4.0, 5.0));
        // No command was buffered in the immediate path.
        assert!(take_commands().is_empty(), "immediate path must not defer");

        clear_world_ptr();
    }
}

#[cfg(test)]
mod dual_path_tests {
    //! Coverage for the deferred-vs-immediate dual paths and the error guards
    //! (null pointer, no world pointer, dead entity, missing component) that the
    //! happy-path read-your-writes tests above do not reach.

    use super::*;
    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use crate::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
    };
    use acacia_ecs::world::World;
    use glam::{Quat, Vec3};

    /// Reset thread-local dispatch state and return an empty world with the
    /// transform component registered.
    fn fresh_world() -> World {
        clear_world_ptr();
        exit_deferred();
        let _ = take_commands();
        end_script_overlay();

        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world
    }

    fn with_transform(world: &mut World) -> FfiEntity {
        let e = world.spawn();
        world.add_component(
            e,
            LocalTransform3D {
                position: Vec3::ZERO,
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        FfiEntity::from(e)
    }

    fn identity_ffi_transform() -> FfiTransform3D {
        FfiTransform3D {
            position: FfiVec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
            rotation: FfiQuat::from(Quat::IDENTITY),
            scale: FfiVec3 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
            },
        }
    }

    #[test]
    fn set_position_null_pointer_returns_invalid_argument() {
        let mut world = fresh_world();
        let entity = with_transform(&mut world);
        set_world_ptr(&mut world as *mut World);

        let status = unsafe { acacia_entity_set_position_3d(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn get_position_null_pointer_returns_invalid_argument() {
        let mut world = fresh_world();
        let entity = with_transform(&mut world);
        set_world_ptr(&mut world as *mut World);

        let status = unsafe { acacia_entity_get_position_3d(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn get_position_without_world_ptr_returns_internal_error() {
        // fresh_world() clears the thread-local pointer; we deliberately leave it unset.
        let mut world = fresh_world();
        let entity = with_transform(&mut world);

        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe { acacia_entity_get_position_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn get_position_on_dead_entity_returns_entity_dead() {
        let mut world = fresh_world();
        let entity = with_transform(&mut world);
        world.despawn(acacia_core::Entity::from(entity));
        set_world_ptr(&mut world as *mut World);

        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe { acacia_entity_get_position_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn immediate_get_position_on_missing_component_returns_component_not_found() {
        let mut world = fresh_world();
        let entity = FfiEntity::from(world.spawn());
        set_world_ptr(&mut world as *mut World);

        let mut out = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let status = unsafe { acacia_entity_get_position_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn immediate_set_position_on_missing_component_returns_component_not_found() {
        let mut world = fresh_world();
        let entity = FfiEntity::from(world.spawn());
        set_world_ptr(&mut world as *mut World);

        let pos = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let status = unsafe { acacia_entity_set_position_3d(entity, &pos) };
        assert_eq!(status, StatusCode::ComponentNotFound);
        assert!(
            take_commands().is_empty(),
            "immediate path must not enqueue"
        );

        clear_world_ptr();
    }

    /// Contrast with the immediate path: a deferred set_position only records an
    /// overlay and queues a command, so it returns Ok even without a live
    /// component (the queued write is reconciled at flush).
    #[test]
    fn deferred_set_position_on_missing_component_is_ok() {
        let mut world = fresh_world();
        let entity = FfiEntity::from(world.spawn());
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        let pos = FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        let status = unsafe { acacia_entity_set_position_3d(entity, &pos) };
        assert_eq!(status, StatusCode::Ok);
        assert!(
            !take_commands().is_empty(),
            "deferred path must enqueue a command"
        );

        end_script_overlay();
        exit_deferred();
        clear_world_ptr();
    }

    /// `set_transform_3d` inserts the component when it is missing (immediate).
    #[test]
    fn immediate_set_transform_adds_component_when_missing() {
        let mut world = fresh_world();
        let e = world.spawn();
        let entity = FfiEntity::from(e);
        set_world_ptr(&mut world as *mut World);

        let status = unsafe { acacia_entity_set_transform_3d(entity, &identity_ffi_transform()) };
        assert_eq!(status, StatusCode::Ok);

        clear_world_ptr();

        let live = world
            .get_component::<LocalTransform3D>(e)
            .expect("set_transform must add the component");
        assert_eq!(live.position, Vec3::new(1.0, 2.0, 3.0));
    }

    // A test-local marker mirroring NodeDimension's wire codes, read back by an
    // installed dimension-lookup hook. Avoids a dependency on acacia-node (which
    // would be a cycle) while exercising the marker-based transform guard.
    #[derive(Clone, Copy)]
    struct TestDim(u8);
    impl acacia_ecs::Component for TestDim {
        fn name() -> &'static str {
            "TestDim"
        }
    }

    fn install_test_dim_lookup() {
        crate::node_guard::install_dimension_lookup(|world, entity| {
            if !world.is_alive(entity) {
                return None;
            }
            world.get_component::<TestDim>(entity).map(|d| d.0)
        });
    }

    fn spawn_dim(world: &mut World, dim: u8) -> FfiEntity {
        world.register_component::<TestDim>("TestDim");
        let e = world.spawn();
        world.add_component(e, TestDim(dim));
        FfiEntity::from(e)
    }

    /// Immediate set_transform_3d on a general-marked node is rejected with
    /// DimensionMismatch and inserts nothing.
    #[test]
    fn immediate_set_transform_on_general_node_is_rejected() {
        install_test_dim_lookup();
        let mut world = fresh_world();
        let entity = spawn_dim(&mut world, crate::node_guard::DIMENSION_GENERAL);
        set_world_ptr(&mut world as *mut World);

        let status = unsafe { acacia_entity_set_transform_3d(entity, &identity_ffi_transform()) };
        assert_eq!(status, StatusCode::DimensionMismatch);

        clear_world_ptr();
        assert!(
            world
                .get_component::<LocalTransform3D>(acacia_core::Entity::from(entity))
                .is_none(),
            "general node must not receive a transform"
        );
    }

    /// Immediate set_transform_3d on a 2D-marked node is rejected: the 3D
    /// transform's dimension disagrees with the marker.
    #[test]
    fn immediate_set_transform_on_2d_node_is_rejected() {
        install_test_dim_lookup();
        let mut world = fresh_world();
        let entity = spawn_dim(&mut world, crate::node_guard::DIMENSION_2D);
        set_world_ptr(&mut world as *mut World);

        let status = unsafe { acacia_entity_set_transform_3d(entity, &identity_ffi_transform()) };
        assert_eq!(status, StatusCode::DimensionMismatch);

        clear_world_ptr();
        assert!(world
            .get_component::<LocalTransform3D>(acacia_core::Entity::from(entity))
            .is_none());
    }

    /// A 3D-marked node still accepts a 3D transform insert.
    #[test]
    fn immediate_set_transform_on_3d_node_is_allowed() {
        install_test_dim_lookup();
        let mut world = fresh_world();
        let entity = spawn_dim(&mut world, crate::node_guard::DIMENSION_3D);
        set_world_ptr(&mut world as *mut World);

        let status = unsafe { acacia_entity_set_transform_3d(entity, &identity_ffi_transform()) };
        assert_eq!(status, StatusCode::Ok);

        clear_world_ptr();
        assert!(world
            .get_component::<LocalTransform3D>(acacia_core::Entity::from(entity))
            .is_some());
    }

    /// Deferred set_transform_3d on a general node is rejected up front and
    /// enqueues nothing.
    #[test]
    fn deferred_set_transform_on_general_node_is_rejected_and_enqueues_nothing() {
        install_test_dim_lookup();
        let mut world = fresh_world();
        let entity = spawn_dim(&mut world, crate::node_guard::DIMENSION_GENERAL);
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        let status = unsafe { acacia_entity_set_transform_3d(entity, &identity_ffi_transform()) };
        assert_eq!(status, StatusCode::DimensionMismatch);

        end_script_overlay();
        exit_deferred();
        assert!(
            take_commands().is_empty(),
            "a rejected deferred set_transform must not enqueue a command"
        );
        clear_world_ptr();
    }

    /// A deferred set_transform on a component-less entity returns Ok (queued),
    /// but a later get_transform still reports ComponentNotFound: read-through
    /// only merges the overlay over a *live* component.
    #[test]
    fn deferred_set_transform_on_missing_component_ok_but_get_not_found() {
        let mut world = fresh_world();
        let entity = FfiEntity::from(world.spawn());
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        let set_status =
            unsafe { acacia_entity_set_transform_3d(entity, &identity_ffi_transform()) };
        assert_eq!(set_status, StatusCode::Ok);

        let mut out = FfiTransform3D {
            position: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            rotation: FfiQuat {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                w: 1.0,
            },
            scale: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        };
        let get_status = unsafe { acacia_entity_get_transform_3d(entity, &mut out) };
        assert_eq!(get_status, StatusCode::ComponentNotFound);

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }
}

#[cfg(test)]
mod world_space_read_your_writes_tests {
    //! Read-your-writes for the WORLD-space transform getters. The local getters
    //! already merge the per-field overlay (see the `tests` module above); these
    //! tests guard that a script's write to a world-space property is visible to
    //! a same-frame read of that property (and of derived reads like Forward) on
    //! the entity itself AND through the full ancestor chain: a same-frame write
    //! to any ANCESTOR (transform field or pending reparent) is reflected in a
    //! child's world read, recomputed via the same affine composition propagation
    //! uses. The centerpiece is `flush_equivalence_golden_matches_propagation`,
    //! which asserts same-frame overlaid reads equal the post-flush propagated
    //! globals bit-for-bit.

    use super::*;
    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use crate::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
    };
    use acacia_ecs::hierarchy::{Children, Parent};
    use acacia_ecs::world::World;
    use glam::{Quat, Vec3};

    /// Build a world with the transform + hierarchy components registered.
    fn fresh_world() -> World {
        clear_world_ptr();
        exit_deferred();
        let _ = take_commands();
        end_script_overlay();

        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        world
    }

    /// Spawn a root entity with the given local transform and a matching global
    /// (as transform propagation would have produced at start-of-phase).
    fn spawn_root(world: &mut World, local: LocalTransform3D) -> FfiEntity {
        let e = world.spawn();
        world.add_component(e, local);
        world.add_component(
            e,
            GlobalTransform3D {
                position: local.position,
                rotation: local.rotation,
                scale: local.scale,
            },
        );
        FfiEntity::from(e)
    }

    fn set_position(entity: FfiEntity, x: f32, y: f32, z: f32) {
        let pos = FfiVec3 { x, y, z };
        let status = unsafe { acacia_entity_set_position_3d(entity, &pos) };
        assert_eq!(status, StatusCode::Ok);
    }

    fn set_transform(entity: FfiEntity, t: FfiTransform3D) {
        let status = unsafe { acacia_entity_set_transform_3d(entity, &t) };
        assert_eq!(status, StatusCode::Ok);
    }

    fn get_global_position(entity: FfiEntity) -> Vec3 {
        let mut out = FfiVec3 {
            x: f32::NAN,
            y: f32::NAN,
            z: f32::NAN,
        };
        let status = unsafe { acacia_entity_get_global_position_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        Vec3::new(out.x, out.y, out.z)
    }

    fn get_global_rotation(entity: FfiEntity) -> Quat {
        let mut out = FfiQuat {
            x: f32::NAN,
            y: f32::NAN,
            z: f32::NAN,
            w: f32::NAN,
        };
        let status = unsafe { acacia_entity_get_global_rotation_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        Quat::from_xyzw(out.x, out.y, out.z, out.w)
    }

    fn get_global_transform(entity: FfiEntity) -> (Vec3, Quat, Vec3) {
        let mut out = FfiTransform3D {
            position: FfiVec3 {
                x: f32::NAN,
                y: f32::NAN,
                z: f32::NAN,
            },
            rotation: FfiQuat {
                x: f32::NAN,
                y: f32::NAN,
                z: f32::NAN,
                w: f32::NAN,
            },
            scale: FfiVec3 {
                x: f32::NAN,
                y: f32::NAN,
                z: f32::NAN,
            },
        };
        let status = unsafe { acacia_entity_get_global_transform_3d(entity, &mut out) };
        assert_eq!(status, StatusCode::Ok);
        (
            Vec3::new(out.position.x, out.position.y, out.position.z),
            Quat::from_xyzw(
                out.rotation.x,
                out.rotation.y,
                out.rotation.z,
                out.rotation.w,
            ),
            Vec3::new(out.scale.x, out.scale.y, out.scale.z),
        )
    }

    fn assert_vec3_eq(actual: Vec3, expected: Vec3, what: &str) {
        assert!(
            (actual - expected).length() < 1e-4,
            "{what}: expected {expected:?}, got {actual:?}"
        );
    }

    fn assert_quat_eq(actual: Quat, expected: Quat, what: &str) {
        // Quaternions q and -q represent the same rotation.
        let dot = actual.dot(expected).abs();
        assert!(
            dot > 0.9999,
            "{what}: expected {expected:?}, got {actual:?} (|dot|={dot})"
        );
    }

    /// FAILING-FIRST repro for engine finding #48: a root entity's own
    /// same-frame world-position write must be visible to a same-frame
    /// world-position read.
    #[test]
    fn root_world_position_read_your_writes() {
        let mut world = fresh_world();
        let e = spawn_root(&mut world, LocalTransform3D::identity());
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // C#'s WorldPosition setter on a root translates to a local-position write.
        set_position(e, 5.0, 6.0, 7.0);
        let got = get_global_position(e);

        assert_vec3_eq(
            got,
            Vec3::new(5.0, 6.0, 7.0),
            "same-frame world-position read must observe own write",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// World-rotation same-frame read-back, plus the derived Forward (+Z) read
    /// that C#'s `Forward` property computes from `WorldRotation`.
    #[test]
    fn root_world_rotation_and_forward_read_your_writes() {
        let mut world = fresh_world();
        let e = spawn_root(&mut world, LocalTransform3D::identity());
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // C#'s WorldRotation setter on a root translates to a full local-transform
        // write (LocalRotation reads the local transform then re-sets it).
        let rot = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        set_transform(
            e,
            FfiTransform3D {
                position: FfiVec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                rotation: FfiQuat::from(rot),
                scale: FfiVec3 {
                    x: 1.0,
                    y: 1.0,
                    z: 1.0,
                },
            },
        );

        assert_quat_eq(
            get_global_rotation(e),
            rot,
            "same-frame world-rotation read must observe own write",
        );

        // Forward = rotate local +Z by WorldRotation. Rotating +Z by +90deg about
        // Y yields +X.
        let forward = Quat::from(FfiQuat::from(get_global_rotation(e))) * Vec3::Z;
        assert_vec3_eq(
            forward,
            Vec3::X,
            "derived Forward must reflect the just-written world rotation",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Mixed sequence: a LOCAL position write on a root must also be visible to a
    /// same-frame WORLD position read (root local == world), and the full global
    /// transform must merge the overlaid field over the live rotation/scale.
    #[test]
    fn local_write_then_world_read_is_coherent_on_root() {
        let mut world = fresh_world();
        let e = spawn_root(
            &mut world,
            LocalTransform3D {
                position: Vec3::ZERO,
                rotation: Quat::from_rotation_z(0.5),
                scale: Vec3::new(2.0, 2.0, 2.0),
            },
        );
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        set_position(e, 1.0, 2.0, 3.0);
        let (pos, rot, scale) = get_global_transform(e);

        assert_vec3_eq(
            pos,
            Vec3::new(1.0, 2.0, 3.0),
            "overlaid local position must read through to the world transform",
        );
        assert_quat_eq(
            rot,
            Quat::from_rotation_z(0.5),
            "untouched world rotation must come from the live transform",
        );
        assert_vec3_eq(
            scale,
            Vec3::new(2.0, 2.0, 2.0),
            "untouched world scale must come from the live transform",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// After the frame boundary the deferred write lands in the live world, and a
    /// next-frame world read (post-propagation) agrees with the same-frame
    /// overlaid read. No divergence across the boundary.
    #[test]
    fn world_read_back_agrees_across_frame_boundary() {
        let mut world = fresh_world();
        let e = spawn_root(&mut world, LocalTransform3D::identity());
        let entity = acacia_core::Entity::from(e);
        set_world_ptr(&mut world as *mut World);
        enter_deferred();

        begin_script_overlay();
        set_position(e, 9.0, 8.0, 7.0);
        let same_frame = get_global_position(e);
        end_script_overlay();

        clear_world_ptr();
        exit_deferred();
        crate::script_commands::flush_core_commands(&mut world);
        // Propagation recomputes GlobalTransform3D from the now-live local write.
        world.propagate_transforms_3d();

        let next_frame = world
            .get_component::<GlobalTransform3D>(entity)
            .unwrap()
            .position;
        assert_vec3_eq(
            next_frame,
            same_frame,
            "next-frame world position must match the same-frame overlaid read",
        );
        assert_vec3_eq(next_frame, Vec3::new(9.0, 8.0, 7.0), "write must be live");
    }

    /// A PARENTED entity's own world-position write reads back correctly: the
    /// overlay must NOT double-apply the parent transform. C#'s WorldPosition
    /// setter computes the local from the parent's world, writes local; the world
    /// getter recombines parent-global with overlaid-local to reproduce the value.
    #[test]
    fn parented_world_position_own_read_your_writes() {
        let mut world = fresh_world();
        // Parent translated to (10,0,0), rotated +90deg about Y, uniform scale 2.
        let parent_rot = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let parent = world.spawn();
        let parent_local = LocalTransform3D {
            position: Vec3::new(10.0, 0.0, 0.0),
            rotation: parent_rot,
            scale: Vec3::new(2.0, 2.0, 2.0),
        };
        world.add_component(parent, parent_local);
        world.add_component(
            parent,
            GlobalTransform3D {
                position: parent_local.position,
                rotation: parent_local.rotation,
                scale: parent_local.scale,
            },
        );

        // Child under that parent, starting at local origin.
        let child = world.spawn();
        world.add_component(child, LocalTransform3D::identity());
        world.add_component(child, GlobalTransform3D::identity());
        world.add_component(child, Parent(parent));
        // Establish the child's start-of-phase global via real propagation.
        world.propagate_transforms_3d();

        let child_ffi = FfiEntity::from(child);
        let parent_global = *world.get_component::<GlobalTransform3D>(parent).unwrap();

        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // Emulate C#'s WorldPosition setter for a parented node: compute local
        // from desired world and the parent's world, then write local.
        let desired_world = Vec3::new(3.0, 4.0, 5.0);
        let unrotated = parent_global.rotation.inverse() * (desired_world - parent_global.position);
        let local = unrotated / parent_global.scale;
        set_position(child_ffi, local.x, local.y, local.z);

        let got = get_global_position(child_ffi);
        assert_vec3_eq(
            got,
            desired_world,
            "parented own world-write must read back as the written world value (no double parent math)",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// FLIPPED (was `world_read_of_child_is_stale_when_parent_moved_known_limitation`):
    /// moving a PARENT and reading a CHILD's world position the SAME frame now
    /// reflects the parent's move. The read-through walks the ancestor chain,
    /// finds the dirty parent, and recombines the child's (untouched) local over
    /// the parent's overlaid global.
    #[test]
    fn world_read_of_child_reflects_same_frame_parent_move() {
        let mut world = fresh_world();
        let parent = world.spawn();
        world.add_component(parent, LocalTransform3D::identity());
        world.add_component(parent, GlobalTransform3D::identity());

        let child = world.spawn();
        world.add_component(child, LocalTransform3D::identity());
        world.add_component(child, GlobalTransform3D::identity());
        world.set_parent(child, parent);
        world.propagate_transforms_3d();

        let parent_ffi = FfiEntity::from(parent);
        let child_ffi = FfiEntity::from(child);

        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // Move the PARENT this frame.
        set_position(parent_ffi, 100.0, 0.0, 0.0);

        // The CHILD (untouched by this script) now reads the world position it
        // WILL have after propagation: child local identity under parent at
        // (100,0,0) -> (100,0,0).
        let child_world = get_global_position(child_ffi);
        assert_vec3_eq(
            child_world,
            Vec3::new(100.0, 0.0, 0.0),
            "child world must reflect the same-frame parent move through the ancestor chain",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// An entity the script did not touch (no overlay entry) reads the live
    /// GlobalTransform3D unchanged: the read-through must not perturb the
    /// non-overlaid path.
    #[test]
    fn untouched_entity_reads_live_global_unchanged() {
        let mut world = fresh_world();
        let e = spawn_root(
            &mut world,
            LocalTransform3D {
                position: Vec3::new(1.0, 2.0, 3.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // No write for `e`.
        let got = get_global_position(e);
        assert_vec3_eq(
            got,
            Vec3::new(1.0, 2.0, 3.0),
            "untouched entity must read its live global position",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    // ---- Ancestor-chain helpers (cross-entity same-frame visibility) ----

    fn set_transform_full(entity: FfiEntity, position: Vec3, rotation: Quat, scale: Vec3) {
        set_transform(
            entity,
            FfiTransform3D {
                position: FfiVec3::from(position),
                rotation: FfiQuat::from(rotation),
                scale: FfiVec3::from(scale),
            },
        );
    }

    fn set_parent(child: FfiEntity, parent: FfiEntity) {
        let status = crate::ffi::hierarchy::acacia_entity_set_parent(child, parent);
        assert_eq!(status, StatusCode::Ok);
    }

    fn remove_parent(child: FfiEntity) {
        let status = crate::ffi::hierarchy::acacia_entity_remove_parent(child);
        assert_eq!(status, StatusCode::Ok);
    }

    /// Add a `LocalTransform3D` + `GlobalTransform3D` to a fresh entity and parent
    /// it under `parent` (maintaining the `Children` list so propagation walks
    /// the subtree). Returns the live (post-propagation) global is the caller's
    /// job to establish.
    fn spawn_under(
        world: &mut World,
        parent: acacia_core::Entity,
        local: LocalTransform3D,
    ) -> acacia_core::Entity {
        let e = world.spawn();
        world.add_component(e, local);
        world.add_component(e, GlobalTransform3D::identity());
        world.set_parent(e, parent);
        e
    }

    /// Grandparent chain (depth 3): a same-frame write at the TOP is reflected at
    /// the BOTTOM, and simultaneous writes at multiple levels compose correctly.
    #[test]
    fn grandparent_chain_multi_level_writes_compose() {
        let mut world = fresh_world();
        // Grandparent at origin, parent local (+2 x), child local (+3 x).
        let gp = world.spawn();
        world.add_component(gp, LocalTransform3D::identity());
        world.add_component(gp, GlobalTransform3D::identity());
        let parent = spawn_under(
            &mut world,
            gp,
            LocalTransform3D {
                position: Vec3::new(2.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        let child = spawn_under(
            &mut world,
            parent,
            LocalTransform3D {
                position: Vec3::new(3.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.propagate_transforms_3d();
        // Sanity: start-of-phase child world = 0 + 2 + 3 = 5.
        assert_vec3_eq(
            world
                .get_component::<GlobalTransform3D>(child)
                .unwrap()
                .position,
            Vec3::new(5.0, 0.0, 0.0),
            "start-of-phase child world",
        );

        let gp_ffi = FfiEntity::from(gp);
        let parent_ffi = FfiEntity::from(parent);
        let child_ffi = FfiEntity::from(child);

        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // (a) Write only at the TOP: move grandparent to (10,0,0). Child must read
        // 10 + 2 + 3 = 15.
        set_position(gp_ffi, 10.0, 0.0, 0.0);
        assert_vec3_eq(
            get_global_position(child_ffi),
            Vec3::new(15.0, 0.0, 0.0),
            "grandparent move alone must reach the grandchild",
        );

        // (b) Add writes at parent and child too: parent local -> (+5 x), child
        // local -> (+1 x). Child must read 10 + 5 + 1 = 16.
        set_position(parent_ffi, 5.0, 0.0, 0.0);
        set_position(child_ffi, 1.0, 0.0, 0.0);
        assert_vec3_eq(
            get_global_position(child_ffi),
            Vec3::new(16.0, 0.0, 0.0),
            "multi-level writes must compose down the chain",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// FLUSH-EQUIVALENCE GOLDEN: a spread of local/world writes (translations,
    /// rotations, scales) across a small hierarchy. Same-frame overlaid world
    /// reads must EQUAL the post-flush propagated globals, bit-for-bit — the
    /// read-path uses the identical `combine` math in the identical order, so the
    /// agreement is exact, not epsilon. (Asserted with a tiny 1e-5 tolerance only
    /// to absorb the f32 noise of building the same affine twice; in practice the
    /// values are identical.)
    #[test]
    fn flush_equivalence_golden_matches_propagation() {
        let mut world = fresh_world();

        // Hierarchy: root -> a -> b, plus root -> c (sibling branch).
        let root = world.spawn();
        world.add_component(
            root,
            LocalTransform3D {
                position: Vec3::new(1.0, -2.0, 0.5),
                rotation: Quat::from_rotation_z(0.3),
                scale: Vec3::new(1.5, 1.5, 1.5),
            },
        );
        world.add_component(root, GlobalTransform3D::identity());
        let a = spawn_under(
            &mut world,
            root,
            LocalTransform3D {
                position: Vec3::new(2.0, 0.0, 1.0),
                rotation: Quat::from_rotation_y(0.7),
                scale: Vec3::new(2.0, 1.0, 1.0),
            },
        );
        let b = spawn_under(
            &mut world,
            a,
            LocalTransform3D {
                position: Vec3::new(0.0, 3.0, -1.0),
                rotation: Quat::from_rotation_x(0.4),
                scale: Vec3::new(1.0, 1.0, 2.0),
            },
        );
        let c = spawn_under(
            &mut world,
            root,
            LocalTransform3D {
                position: Vec3::new(-1.0, 1.0, 1.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.propagate_transforms_3d();
        // NB: we deliberately do NOT clear change bits here. The flush path
        // mutates locals in place via `get_component_mut`, which does not set
        // dirty bits, so propagation relies on the spawn-time added/dirty bits
        // (still live this frame) to recompute — exactly as the production frame
        // does (writes land before the in-frame change bits are cleared).

        let root_ffi = FfiEntity::from(root);
        let a_ffi = FfiEntity::from(a);
        let b_ffi = FfiEntity::from(b);
        let c_ffi = FfiEntity::from(c);

        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // A pseudo-random-ish spread of writes across levels and kinds.
        // root: full transform write (translate + rotate + scale).
        set_transform_full(
            root_ffi,
            Vec3::new(5.0, 6.0, -3.0),
            Quat::from_rotation_y(1.1),
            Vec3::new(2.0, 2.0, 2.0),
        );
        // a: position only (local).
        set_position(a_ffi, -4.0, 2.0, 3.0);
        // b: full transform (rotation + scale + translation).
        set_transform_full(
            b_ffi,
            Vec3::new(1.0, -1.0, 0.5),
            Quat::from_rotation_z(0.9) * Quat::from_rotation_x(0.2),
            Vec3::new(0.5, 1.5, 1.0),
        );
        // c untouched (sibling): its world still changes because root moved.

        // Capture same-frame overlaid reads for every node.
        let same_frame: Vec<(acacia_core::Entity, FfiEntity)> =
            vec![(root, root_ffi), (a, a_ffi), (b, b_ffi), (c, c_ffi)];
        let reads: Vec<(Vec3, Quat, Vec3)> = same_frame
            .iter()
            .map(|&(_, ffi)| get_global_transform(ffi))
            .collect();

        // Tear down the deferred scope and apply the writes, then propagate.
        end_script_overlay();
        exit_deferred();
        clear_world_ptr();
        crate::script_commands::flush_core_commands(&mut world);
        world.propagate_transforms_3d();

        for (i, &(entity, _)) in same_frame.iter().enumerate() {
            let g = *world.get_component::<GlobalTransform3D>(entity).unwrap();
            let (rp, rr, rs) = reads[i];
            assert_vec3_eq(rp, g.position, "flush-equivalence position");
            assert_quat_eq(rr, g.rotation, "flush-equivalence rotation");
            assert_vec3_eq(rs, g.scale, "flush-equivalence scale");
        }
    }

    /// Pending reparent: reparent A under B via the overlay, move B, then read A's
    /// world pose the SAME frame -> A composes under the NEW parent. Also covers
    /// reparent-to-root.
    #[test]
    fn pending_reparent_reads_under_new_parent() {
        let mut world = fresh_world();
        // a starts as a root at (1,0,0); b is a root at (50,0,0).
        let a = world.spawn();
        world.add_component(
            a,
            LocalTransform3D {
                position: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(a, GlobalTransform3D::identity());
        let b = world.spawn();
        world.add_component(b, LocalTransform3D::identity());
        world.add_component(b, GlobalTransform3D::identity());
        world.propagate_transforms_3d();

        let a_ffi = FfiEntity::from(a);
        let b_ffi = FfiEntity::from(b);

        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // Reparent A under B (overlay), then move B to (50,0,0). A keeps its local
        // (1,0,0); under B at (50,0,0) its world is (51,0,0).
        set_parent(a_ffi, b_ffi);
        set_position(b_ffi, 50.0, 0.0, 0.0);
        assert_vec3_eq(
            get_global_position(a_ffi),
            Vec3::new(51.0, 0.0, 0.0),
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
    fn pending_reparent_to_root_drops_parent_contribution() {
        let mut world = fresh_world();
        let parent = world.spawn();
        world.add_component(
            parent,
            LocalTransform3D {
                position: Vec3::new(100.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(parent, GlobalTransform3D::identity());
        let child = spawn_under(
            &mut world,
            parent,
            LocalTransform3D {
                position: Vec3::new(5.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.propagate_transforms_3d();
        // Sanity: child world = 105 under the parent.
        assert_vec3_eq(
            world
                .get_component::<GlobalTransform3D>(child)
                .unwrap()
                .position,
            Vec3::new(105.0, 0.0, 0.0),
            "start-of-phase child world under parent",
        );

        let child_ffi = FfiEntity::from(child);

        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // Detach the child to root this frame: its local (5,0,0) becomes world.
        remove_parent(child_ffi);
        assert_vec3_eq(
            get_global_position(child_ffi),
            Vec3::new(5.0, 0.0, 0.0),
            "detached child must read its local as world (parent dropped same-frame)",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    /// Rotation + scale composition: a parent rotated +90deg about Y with a child
    /// offset +1 on local X. The child's world position must rotate accordingly
    /// (to ~(0,0,-1)), and a parent scale must multiply the child's world offset.
    #[test]
    fn rotation_and_scale_compose_through_ancestor() {
        let mut world = fresh_world();
        let parent = world.spawn();
        world.add_component(parent, LocalTransform3D::identity());
        world.add_component(parent, GlobalTransform3D::identity());
        let child = spawn_under(
            &mut world,
            parent,
            LocalTransform3D {
                position: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.propagate_transforms_3d();

        let parent_ffi = FfiEntity::from(parent);
        let child_ffi = FfiEntity::from(child);

        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // Rotate the parent +90deg about Y this frame. Child local +X -> world -Z.
        set_transform_full(
            parent_ffi,
            Vec3::ZERO,
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            Vec3::ONE,
        );
        assert_vec3_eq(
            get_global_position(child_ffi),
            Vec3::new(0.0, 0.0, -1.0),
            "child world must rotate with the same-frame parent rotation",
        );
        // Child world rotation equals the parent rotation (child local identity).
        assert_quat_eq(
            get_global_rotation(child_ffi),
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            "child world rotation must inherit the parent's same-frame rotation",
        );

        // Now also scale the parent by 3 uniform: child world offset scales to 3.
        set_transform_full(
            parent_ffi,
            Vec3::ZERO,
            Quat::IDENTITY,
            Vec3::new(3.0, 3.0, 3.0),
        );
        assert_vec3_eq(
            get_global_position(child_ffi),
            Vec3::new(3.0, 0.0, 0.0),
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
    fn unrelated_entity_writes_do_not_dirty_clean_chain() {
        let mut world = fresh_world();
        let clean = spawn_root(
            &mut world,
            LocalTransform3D {
                position: Vec3::new(7.0, 8.0, 9.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        let unrelated = spawn_root(&mut world, LocalTransform3D::identity());
        world.propagate_transforms_3d();

        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // Write to the UNRELATED root only.
        set_position(unrelated, 1000.0, 0.0, 0.0);

        // The clean, unrelated entity must still read its live global.
        assert_vec3_eq(
            get_global_position(clean),
            Vec3::new(7.0, 8.0, 9.0),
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
    fn overlay_parent_cycle_falls_back_to_live() {
        let mut world = fresh_world();
        let a = spawn_root(
            &mut world,
            LocalTransform3D {
                position: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        let b = spawn_root(
            &mut world,
            LocalTransform3D {
                position: Vec3::new(2.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.propagate_transforms_3d();
        let a_entity = acacia_core::Entity::from(a);
        let b_entity = acacia_core::Entity::from(b);

        set_world_ptr(&mut world as *mut World);
        enter_deferred();
        begin_script_overlay();

        // Forge a cycle directly in the parent overlay: A's parent is B, B's is A.
        crate::script_commands::overlay_record_parent(a_entity, Some(b_entity));
        crate::script_commands::overlay_record_parent(b_entity, Some(a_entity));

        // Must terminate (visited guard) and fall back to the live global.
        assert_vec3_eq(
            get_global_position(a),
            Vec3::new(1.0, 0.0, 0.0),
            "cycle must fall back to A's live global, not hang",
        );
        assert_vec3_eq(
            get_global_position(b),
            Vec3::new(2.0, 0.0, 0.0),
            "cycle must fall back to B's live global, not hang",
        );

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }
}
