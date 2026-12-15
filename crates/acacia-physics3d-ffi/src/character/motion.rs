use acacia_physics3d::CharacterMotionBuffer3D;
use acacia_scripting_core::ffi::access::with_alive_resource_mut;
use acacia_scripting_core::{FfiEntity, StatusCode};

/// Queue a character motion. The actual movement happens during the Update phase
/// when the `character_move_3d` system runs.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller3d_move(entity: FfiEntity, x: f32, y: f32, z: f32) -> StatusCode {
    with_alive_resource_mut::<CharacterMotionBuffer3D>(
        entity,
        "CharacterMotionBuffer resource not found",
        |e, buffer| {
            buffer.add_motion(e, glam::Vec3::new(x, y, z));
            StatusCode::Ok
        },
    )
}
