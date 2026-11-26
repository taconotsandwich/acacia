use acacia_physics3d::CharacterController3D;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode};

/// Set the skin width of the character controller.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller3d_set_skin_width(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<CharacterController3D>(e).is_none() {
                set_last_error("entity has no CharacterController3D");
                return StatusCode::ComponentNotFound;
            }
            script_commands::push_world_command(move |world| {
                if let Some(cc) = world.get_component_mut::<CharacterController3D>(e) {
                    cc.skin_width = value;
                }
            });
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<CharacterController3D>(e) {
            Some(cc) => {
                cc.skin_width = value;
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

/// Set the slope limit of the character controller (radians).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller3d_set_slope_limit(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<CharacterController3D>(e).is_none() {
                set_last_error("entity has no CharacterController3D");
                return StatusCode::ComponentNotFound;
            }
            script_commands::push_world_command(move |world| {
                if let Some(cc) = world.get_component_mut::<CharacterController3D>(e) {
                    cc.slope_limit = value;
                }
            });
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<CharacterController3D>(e) {
            Some(cc) => {
                cc.slope_limit = value;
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

/// Set the step height of the character controller.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller3d_set_step_height(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<CharacterController3D>(e).is_none() {
                set_last_error("entity has no CharacterController3D");
                return StatusCode::ComponentNotFound;
            }
            script_commands::push_world_command(move |world| {
                if let Some(cc) = world.get_component_mut::<CharacterController3D>(e) {
                    cc.step_height = value;
                }
            });
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<CharacterController3D>(e) {
            Some(cc) => {
                cc.step_height = value;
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
