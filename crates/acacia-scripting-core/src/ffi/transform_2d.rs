//! FFI for 2D transform components. Parallels `ffi/transform.rs` (3D).
//!
//! All rotation values cross the FFI in **radians**. C# wrappers convert to
//! degrees on the managed side per the pinned 2D conventions.

use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use glam::Vec2;

use crate::error_buffer::set_last_error;
use crate::ffi::{access, world_ptr::with_world};
use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiTransform2D, FfiVec2};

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
                unsafe { *out = ffi_transform_2d(*lt) };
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
                unsafe { *out = ffi_vec2(lt.position) };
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
                unsafe { *out = lt.rotation };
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
