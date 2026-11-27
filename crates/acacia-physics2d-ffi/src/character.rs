use acacia_core::Entity;
use acacia_physics2d::components::CharacterController2D;
use acacia_physics2d::systems::CharacterMotionBuffer2D;
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode, report};
use glam::Vec2;

use super::types::vec2_to_ffi;

// ---------------------------------------------------------------------------
// CharacterController2D — mirrors the 3D `acacia_character_*` surface in
// `acacia-physics3d`, modulo Vec3 → Vec2.
// ---------------------------------------------------------------------------

/// Queue a 2D character movement for the current frame. The actual motion is
/// resolved by `character_move_2d` in `Phase::Update` with slide / step /
/// ground-detection logic.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller2d_move(
    entity: FfiEntity,
    x: f32,
    y: f32,
) -> StatusCode {
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_resource_mut::<CharacterMotionBuffer2D>() {
            Some(buffer) => {
                buffer.add_motion(e, Vec2::new(x, y));
                StatusCode::Ok
            }
            None => {
                set_last_error("CharacterMotionBuffer2D resource not found");
                StatusCode::InternalError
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

/// Read whether the 2D character controller is grounded.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller2d_get_is_grounded(
    entity: FfiEntity,
    out: Out<'_, u8>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<CharacterController2D>(e) {
            Some(cc) => {
                out.write(if cc.is_grounded { 1 } else { 0 });
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no CharacterController2D");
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

/// Read the 2D ground-surface normal under the character.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller2d_get_ground_normal(
    entity: FfiEntity,
    out: Out<'_, FfiVec2>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<CharacterController2D>(e) {
            Some(cc) => {
                out.write(vec2_to_ffi(cc.ground_normal));
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no CharacterController2D");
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

/// Read the 2D character displacement from the last move resolution.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller2d_get_velocity(
    entity: FfiEntity,
    out: Out<'_, FfiVec2>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<CharacterController2D>(e) {
            Some(cc) => {
                out.write(vec2_to_ffi(cc.velocity));
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no CharacterController2D");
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

/// Set the 2D character controller's skin width.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller2d_set_skin_width(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<CharacterController2D>(e).is_none() {
                set_last_error("entity has no CharacterController2D");
                return StatusCode::ComponentNotFound;
            }
            script_commands::push_world_command(move |world| {
                if let Some(cc) = world.get_component_mut::<CharacterController2D>(e) {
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
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<CharacterController2D>(e) {
            Some(cc) => {
                cc.skin_width = value;
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no CharacterController2D");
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

/// Set the 2D character controller's slope limit (radians).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller2d_set_slope_limit(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<CharacterController2D>(e).is_none() {
                set_last_error("entity has no CharacterController2D");
                return StatusCode::ComponentNotFound;
            }
            script_commands::push_world_command(move |world| {
                if let Some(cc) = world.get_component_mut::<CharacterController2D>(e) {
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
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<CharacterController2D>(e) {
            Some(cc) => {
                cc.slope_limit = value;
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no CharacterController2D");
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

/// Set the 2D character controller's step height.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller2d_set_step_height(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<CharacterController2D>(e).is_none() {
                set_last_error("entity has no CharacterController2D");
                return StatusCode::ComponentNotFound;
            }
            script_commands::push_world_command(move |world| {
                if let Some(cc) = world.get_component_mut::<CharacterController2D>(e) {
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
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<CharacterController2D>(e) {
            Some(cc) => {
                cc.step_height = value;
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no CharacterController2D");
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
