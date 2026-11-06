use crate::CharacterController3D;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode};

/// Read whether the character is grounded.
///
/// # Safety
///
/// `out` must point to a valid, writable `u8`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_character_controller3d_get_is_grounded(
    entity: FfiEntity,
    out: *mut u8,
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
        match world.get_component::<CharacterController3D>(e) {
            Some(cc) => {
                unsafe { *out = if cc.is_grounded { 1 } else { 0 } };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no CharacterController3D");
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

/// Read the ground normal of the character.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec3`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_character_controller3d_get_ground_normal(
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
        match world.get_component::<CharacterController3D>(e) {
            Some(cc) => {
                unsafe { *out = FfiVec3::from(cc.ground_normal) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no CharacterController3D");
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

/// Read the velocity of the character (displacement from last frame).
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec3`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_character_controller3d_get_velocity(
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
        match world.get_component::<CharacterController3D>(e) {
            Some(cc) => {
                unsafe { *out = FfiVec3::from(cc.velocity) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no CharacterController3D");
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
