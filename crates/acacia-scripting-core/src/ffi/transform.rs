use acacia_ecs::transform::{GlobalTransform, LocalTransform};

use crate::error_buffer::set_last_error;
use crate::ffi::{access, world_ptr::with_world};
use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiQuat, FfiTransform, FfiVec3};

/// Copy the entity's `LocalTransform` into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiTransform`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_transform(
    entity: FfiEntity,
    out: *mut FfiTransform,
) -> StatusCode {
    tracing::trace!("acacia_entity_get_transform called entity={:?}", entity);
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
        match world.get_component::<LocalTransform>(e) {
            Some(lt) => {
                unsafe { *out = FfiTransform::from(*lt) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no LocalTransform");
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

/// Overwrite the entity's `LocalTransform` with the value at `transform`.
/// If the entity does not have a `LocalTransform`, one is added.
///
/// # Safety
///
/// `transform` must point to a valid, readable `FfiTransform`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_transform(
    entity: FfiEntity,
    transform: *const FfiTransform,
) -> StatusCode {
    tracing::trace!("acacia_entity_set_transform called entity={:?}", entity);
    if transform.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    if crate::script_commands::is_deferred() {
        let ffi_t = unsafe { *transform };
        access::enqueue(crate::script_commands::CoreCommand::SetTransform {
            entity: acacia_core::Entity::from(entity),
            transform: ffi_t,
        });
        return StatusCode::Ok;
    }

    let e = acacia_core::Entity::from(entity);
    let ffi_t = unsafe { *transform };
    match access::insert_component(e, LocalTransform::from(ffi_t)) {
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

/// Copy the entity's position (from its `LocalTransform`) into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec3`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_position(
    entity: FfiEntity,
    out: *mut FfiVec3,
) -> StatusCode {
    tracing::trace!("acacia_entity_get_position called entity={:?}", entity);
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
        match world.get_component::<LocalTransform>(e) {
            Some(lt) => {
                unsafe { *out = FfiVec3::from(lt.position) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no LocalTransform");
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

/// Set only the position field of the entity's `LocalTransform`.
/// The entity must already have a `LocalTransform` component.
///
/// # Safety
///
/// `position` must point to a valid, readable `FfiVec3`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_position(
    entity: FfiEntity,
    position: *const FfiVec3,
) -> StatusCode {
    tracing::trace!("acacia_entity_set_position called entity={:?}", entity);
    if position.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    if crate::script_commands::is_deferred() {
        let pos = unsafe { *position };
        access::enqueue(crate::script_commands::CoreCommand::SetPosition {
            entity: acacia_core::Entity::from(entity),
            position: [pos.x, pos.y, pos.z],
        });
        return StatusCode::Ok;
    }

    let e = acacia_core::Entity::from(entity);
    let pos: glam::Vec3 = unsafe { (*position).into() };
    match access::write_component::<LocalTransform, _>(e, |lt| {
        lt.position = pos;
    }) {
        Ok(()) => StatusCode::Ok,
        Err(StatusCode::EntityDead) => {
            set_last_error("entity is not alive");
            StatusCode::EntityDead
        }
        Err(StatusCode::ComponentNotFound) => {
            set_last_error("entity has no LocalTransform");
            StatusCode::ComponentNotFound
        }
        Err(StatusCode::InternalError) => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
        Err(status) => status,
    }
}

/// Copy the entity's `GlobalTransform` into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiTransform`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_global_transform(
    entity: FfiEntity,
    out: *mut FfiTransform,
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
        match world.get_component::<GlobalTransform>(e) {
            Some(gt) => {
                unsafe {
                    *out = FfiTransform {
                        position: FfiVec3::from(gt.position),
                        rotation: FfiQuat::from(gt.rotation),
                        scale: FfiVec3::from(gt.scale),
                    }
                };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no GlobalTransform");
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

/// Copy the entity's world-space position (from its `GlobalTransform`) into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec3`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_global_position(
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
        match world.get_component::<GlobalTransform>(e) {
            Some(gt) => {
                unsafe { *out = FfiVec3::from(gt.position) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no GlobalTransform");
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

/// Copy the entity's world-space rotation (from its `GlobalTransform`) into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiQuat`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_global_rotation(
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
        match world.get_component::<GlobalTransform>(e) {
            Some(gt) => {
                unsafe { *out = FfiQuat::from(gt.rotation) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no GlobalTransform");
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
