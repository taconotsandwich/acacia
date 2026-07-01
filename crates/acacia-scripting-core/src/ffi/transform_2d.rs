//! FFI for 2D transform components. Parallels `ffi/transform3d.rs`.
//!
//! All rotation values cross the FFI in **radians**. C# wrappers convert to
//! degrees on the managed side per the pinned 2D conventions.

use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use glam::Vec2;

use crate::error_buffer::set_last_error;
use crate::ffi::{access, world_ptr::with_world};
use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiTransform2D, FfiVec2};

#[path = "transform_2d/read_through.rs"]
mod read_through;
use read_through::overlaid_global_transform_2d;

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
#[path = "transform_2d/tests.rs"]
mod tests;
