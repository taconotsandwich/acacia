use acacia_physics3d::CharacterController3D;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::access::read_component_out;
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode};

const MISSING_CONTROLLER: &str = "entity has no CharacterController3D";

/// Read whether the character is grounded.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller3d_get_is_grounded(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        read_component_out::<CharacterController3D, _>(entity, MISSING_CONTROLLER, out, |cc| u8::from(cc.is_grounded))
    })
}

/// Read the ground normal of the character.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller3d_get_ground_normal(
    entity: FfiEntity,
    out: Out<'_, FfiVec3>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        read_component_out::<CharacterController3D, _>(entity, MISSING_CONTROLLER, out, |cc| {
            FfiVec3::from(cc.ground_normal)
        })
    })
}

/// Read the velocity of the character (displacement from last frame).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller3d_get_velocity(entity: FfiEntity, out: Out<'_, FfiVec3>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        read_component_out::<CharacterController3D, _>(entity, MISSING_CONTROLLER, out, |cc| FfiVec3::from(cc.velocity))
    })
}
