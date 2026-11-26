use acacia_physics3d::CharacterMotionBuffer3D;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, StatusCode};

/// Queue a character motion. The actual movement happens during the Update phase
/// when the `character_move` system runs.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_character_controller3d_move(
    entity: FfiEntity,
    x: f32,
    y: f32,
    z: f32,
) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_resource_mut::<CharacterMotionBuffer3D>() {
            Some(buffer) => {
                buffer.add_motion(e, glam::Vec3::new(x, y, z));
                StatusCode::Ok
            }
            None => {
                set_last_error("CharacterMotionBuffer resource not found");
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
