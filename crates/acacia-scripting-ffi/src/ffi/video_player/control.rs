use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_video::VideoPlayer;

use super::COMPONENT_NAME;

/// # Safety
///
/// The world pointer must be set before calling this function.
#[no_mangle]
pub unsafe extern "C" fn acacia_video_player_seek(entity: FfiEntity, seconds: f64) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<VideoPlayer>(e) {
            Some(vp) => {
                vp.seek(seconds);
                StatusCode::Ok
            }
            None => {
                set_last_error(&format!("entity has no {COMPONENT_NAME}"));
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

/// # Safety
///
/// The world pointer must be set before calling this function.
#[no_mangle]
pub unsafe extern "C" fn acacia_video_player_seek_frame(
    entity: FfiEntity,
    frame: u32,
) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<VideoPlayer>(e) {
            Some(vp) => {
                vp.seek_frame(frame);
                StatusCode::Ok
            }
            None => {
                set_last_error(&format!("entity has no {COMPONENT_NAME}"));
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
