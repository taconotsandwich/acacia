use acacia_core::Entity;
use acacia_physics3d::CharacterController3D;
use acacia_scripting_core::checked_write;
use acacia_scripting_core::{FfiEntity, StatusCode};

const CHARACTER_CONTROLLER_3D_OVERLAY_KEY: &str = "acacia.character_controller3d.component";
const MISSING_CONTROLLER: &str = "entity has no CharacterController3D";

/// Set the skin width of the character controller.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller3d_set_skin_width(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        checked_write::write_component::<CharacterController3D, _, &'static str>(
            Entity::from(entity),
            CHARACTER_CONTROLLER_3D_OVERLAY_KEY,
            MISSING_CONTROLLER,
            |_| Ok(value),
            |cc, val| {
                cc.skin_width = val;
            },
        )
    })
}

/// Set the slope limit of the character controller (radians).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller3d_set_slope_limit(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        checked_write::write_component::<CharacterController3D, _, &'static str>(
            Entity::from(entity),
            CHARACTER_CONTROLLER_3D_OVERLAY_KEY,
            MISSING_CONTROLLER,
            |_| Ok(value),
            |cc, val| {
                cc.slope_limit = val;
            },
        )
    })
}

/// Set the step height of the character controller.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller3d_set_step_height(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        checked_write::write_component::<CharacterController3D, _, &'static str>(
            Entity::from(entity),
            CHARACTER_CONTROLLER_3D_OVERLAY_KEY,
            MISSING_CONTROLLER,
            |_| Ok(value),
            |cc, val| {
                cc.step_height = val;
            },
        )
    })
}
