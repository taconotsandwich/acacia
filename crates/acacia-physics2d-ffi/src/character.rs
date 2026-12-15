use acacia_physics2d::components::CharacterController2D;
use acacia_physics2d::systems::CharacterMotionBuffer2D;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::access::{
    read_component_out, with_alive_resource_mut, write_existing_component_or_defer,
};
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};
use glam::Vec2;

const MISSING_CONTROLLER: &str = "entity has no CharacterController2D";

/// Queue a 2D character movement for the current frame. The actual motion is
/// resolved by `character_move_2d` in `Phase::Update` with slide / step /
/// ground-detection logic.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller2d_move_by(entity: FfiEntity, x: f32, y: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_alive_resource_mut::<CharacterMotionBuffer2D>(
            entity,
            "CharacterMotionBuffer2D resource not found",
            |e, buffer| {
                buffer.move_by(e, Vec2::new(x, y));
                StatusCode::Ok
            },
        )
    })
}

/// Read whether the 2D character controller is grounded.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller2d_get_is_grounded(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        read_component_out::<CharacterController2D, _>(entity, MISSING_CONTROLLER, out, |cc| u8::from(cc.is_grounded))
    })
}

/// Read the 2D ground-surface normal under the character.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller2d_get_ground_normal(
    entity: FfiEntity,
    out: Out<'_, FfiVec2>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        read_component_out::<CharacterController2D, _>(entity, MISSING_CONTROLLER, out, |cc| {
            FfiVec2::from(cc.ground_normal)
        })
    })
}

/// Read the 2D character displacement from the last move resolution.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller2d_get_velocity(entity: FfiEntity, out: Out<'_, FfiVec2>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        read_component_out::<CharacterController2D, _>(entity, MISSING_CONTROLLER, out, |cc| FfiVec2::from(cc.velocity))
    })
}

/// Set the 2D character controller's skin width.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller2d_set_skin_width(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        write_existing_component_or_defer::<CharacterController2D>(entity, MISSING_CONTROLLER, move |cc| {
            cc.skin_width = value;
        })
    })
}

/// Set the 2D character controller's slope limit (radians).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller2d_set_slope_limit(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        write_existing_component_or_defer::<CharacterController2D>(entity, MISSING_CONTROLLER, move |cc| {
            cc.slope_limit = value;
        })
    })
}

/// Set the 2D character controller's step height.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller2d_set_step_height(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        write_existing_component_or_defer::<CharacterController2D>(entity, MISSING_CONTROLLER, move |cc| {
            cc.step_height = value;
        })
    })
}
