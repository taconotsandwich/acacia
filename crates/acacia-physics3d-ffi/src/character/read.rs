use acacia_physics3d::CharacterController3D;
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode, report};

/// Read whether the character is grounded.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller3d_get_is_grounded(
    entity: FfiEntity,
    out: Out<'_, u8>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<CharacterController3D>(e) {
            Some(cc) => {
                out.write(if cc.is_grounded { 1 } else { 0 });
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller3d_get_ground_normal(
    entity: FfiEntity,
    out: Out<'_, FfiVec3>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<CharacterController3D>(e) {
            Some(cc) => {
                out.write(FfiVec3::from(cc.ground_normal));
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller3d_get_velocity(
    entity: FfiEntity,
    out: Out<'_, FfiVec3>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<CharacterController3D>(e) {
            Some(cc) => {
                out.write(FfiVec3::from(cc.velocity));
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
