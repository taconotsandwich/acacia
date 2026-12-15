use acacia_physics3d::CharacterController3D;
use acacia_scripting_core::ffi::access::write_existing_component_or_defer;
use acacia_scripting_core::{FfiEntity, StatusCode};

const MISSING_CONTROLLER: &str = "entity has no CharacterController3D";

/// Set the skin width of the character controller.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller3d_set_skin_width(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        write_existing_component_or_defer::<CharacterController3D>(entity, MISSING_CONTROLLER, move |cc| {
            cc.skin_width = value;
        })
    })
}

/// Set the slope limit of the character controller (radians).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller3d_set_slope_limit(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        write_existing_component_or_defer::<CharacterController3D>(entity, MISSING_CONTROLLER, move |cc| {
            cc.slope_limit = value;
        })
    })
}

/// Set the step height of the character controller.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller3d_set_step_height(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        write_existing_component_or_defer::<CharacterController3D>(entity, MISSING_CONTROLLER, move |cc| {
            cc.step_height = value;
        })
    })
}
