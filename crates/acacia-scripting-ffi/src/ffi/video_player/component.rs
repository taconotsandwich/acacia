use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, FfiVideoPlayer, StatusCode};
use acacia_video::{PlaybackState, VideoPlayer, VideoRenderMode, WorldVideoTextures};

use super::COMPONENT_NAME;

/// Generic-overlay key for deferred `VideoPlayer` transport writes.
const VIDEO_PLAYER_KEY: &str = "acacia.video_player.value";

// Compile-time guard on the Rust FFI layout. The shared generated
// `layout_assertions.rs` is frozen (a bindgen-emitter regression on tuple types
// keeps it from being regenerated), so it does not cover newer structs like this
// one; assert the layout locally instead. The C# side is checked by
// `VideoApiTests.FfiVideoPlayer_LayoutIsStable`.
const _: () = {
    assert!(std::mem::size_of::<FfiVideoPlayer>() == 56);
    assert!(std::mem::offset_of!(FfiVideoPlayer, time) == 0);
    assert!(std::mem::offset_of!(FfiVideoPlayer, length) == 8);
    assert!(std::mem::offset_of!(FfiVideoPlayer, texture) == 16);
    assert!(std::mem::offset_of!(FfiVideoPlayer, speed) == 24);
    assert!(std::mem::offset_of!(FfiVideoPlayer, frame_rate) == 28);
    assert!(std::mem::offset_of!(FfiVideoPlayer, frame) == 32);
    assert!(std::mem::offset_of!(FfiVideoPlayer, frame_count) == 36);
    assert!(std::mem::offset_of!(FfiVideoPlayer, width) == 40);
    assert!(std::mem::offset_of!(FfiVideoPlayer, height) == 44);
    assert!(std::mem::offset_of!(FfiVideoPlayer, looping) == 48);
    assert!(std::mem::offset_of!(FfiVideoPlayer, render_mode) == 49);
    assert!(std::mem::offset_of!(FfiVideoPlayer, desired_state) == 50);
    assert!(std::mem::offset_of!(FfiVideoPlayer, state) == 51);
    assert!(std::mem::offset_of!(FfiVideoPlayer, has_clip) == 52);
    assert!(std::mem::offset_of!(FfiVideoPlayer, is_prepared) == 53);
};

#[derive(Clone, Copy)]
struct VideoTransportWrite {
    looping: bool,
    speed: f32,
    render_mode: VideoRenderMode,
    desired_state: PlaybackState,
}

fn bool_from_u8(value: u8, name: &str) -> Result<bool, StatusCode> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => {
            set_last_error(&format!("{name} must be 0 or 1"));
            Err(StatusCode::InvalidArgument)
        }
    }
}

fn state_from_u8(v: u8) -> Option<PlaybackState> {
    match v {
        0 => Some(PlaybackState::Stopped),
        1 => Some(PlaybackState::Playing),
        2 => Some(PlaybackState::Paused),
        _ => None,
    }
}

fn render_mode_from_u8(v: u8) -> Option<VideoRenderMode> {
    match v {
        0 => Some(VideoRenderMode::MaterialOverride),
        1 => Some(VideoRenderMode::ApiOnly),
        _ => None,
    }
}

fn validate_transport_write(data: FfiVideoPlayer) -> Result<VideoTransportWrite, StatusCode> {
    let looping = bool_from_u8(data.looping, "VideoPlayer.looping")?;
    if !data.speed.is_finite() || data.speed < 0.0 {
        set_last_error("VideoPlayer.speed must be finite and non-negative");
        return Err(StatusCode::InvalidArgument);
    }
    let Some(render_mode) = render_mode_from_u8(data.render_mode) else {
        set_last_error("VideoPlayer.render_mode must be 0 or 1");
        return Err(StatusCode::InvalidArgument);
    };
    let Some(desired_state) = state_from_u8(data.desired_state) else {
        set_last_error("VideoPlayer.desired_state must be 0, 1, or 2");
        return Err(StatusCode::InvalidArgument);
    };

    Ok(VideoTransportWrite {
        looping,
        speed: data.speed,
        render_mode,
        desired_state,
    })
}

/// Snapshot a component into its FFI POD form (read-only fields included).
///
/// `texture` is left 0 here; the caller fills it from `WorldVideoTextures`,
/// which it can read while this only borrows the component.
fn read_component(vp: &VideoPlayer) -> FfiVideoPlayer {
    FfiVideoPlayer {
        time: vp.position(),
        length: vp.duration,
        texture: 0,
        speed: vp.speed,
        frame_rate: vp.frame_rate,
        frame: vp
            .live
            .as_ref()
            .map_or(0, |live| live.current_index.min(u32::MAX as usize) as u32),
        frame_count: vp.frame_count,
        width: vp.width,
        height: vp.height,
        looping: u8::from(vp.looping),
        render_mode: vp.render_mode as u8,
        desired_state: vp.desired_state as u8,
        state: vp.state() as u8,
        has_clip: u8::from(vp.has_clip()),
        // "Prepared" once the assigned clip's frames have decoded. `clip` is now
        // a serializable `AssetRef`, so readiness is observed via the resolved
        // handle cached in `clip_handle` (set directly by `set_clip`, or resolved
        // from the ref by the world system), matching the prior handle-field
        // semantics without requiring a world tick first.
        is_prepared: u8::from(vp.clip_handle.as_ref().and_then(|h| h.get()).is_some()),
    }
}

/// Apply the writable fields from an FFI struct. Time, length, texture, frame
/// metadata, dimensions, prepared state, and playback state readbacks are
/// ignored on write.
fn apply_component(vp: &mut VideoPlayer, write: VideoTransportWrite) {
    vp.looping = write.looping;
    vp.speed = write.speed;
    vp.render_mode = write.render_mode;
    vp.desired_state = write.desired_state;
}

/// # Safety
///
/// `out` must point to a writable `FfiVideoPlayer`.
#[no_mangle]
pub unsafe extern "C" fn acacia_video_player_get(
    entity: FfiEntity,
    out: *mut FfiVideoPlayer,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if let Some(value) = script_commands::overlay_get_value(e, VIDEO_PLAYER_KEY) {
            unsafe { *out = value };
            return StatusCode::Ok;
        }
        // The runtime texture handle (the surface seam) lives in a resource, not
        // the component; resolve it before borrowing the component below.
        let texture = world
            .get_resource::<WorldVideoTextures>()
            .and_then(|t| t.texture_for(e))
            .map_or(0, |h| h.to_bits());
        match world.get_component::<VideoPlayer>(e) {
            Some(vp) => {
                let mut ffi = read_component(vp);
                ffi.texture = texture;
                unsafe { *out = ffi };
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
/// `data` must point to a readable `FfiVideoPlayer`.
#[no_mangle]
pub unsafe extern "C" fn acacia_video_player_set(
    entity: FfiEntity,
    data: *const FfiVideoPlayer,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let data = unsafe { *data };
    let write = match validate_transport_write(data) {
        Ok(write) => write,
        Err(status) => return status,
    };

    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<VideoPlayer>(e).is_none() {
                set_last_error(&format!("entity has no {COMPONENT_NAME}"));
                return StatusCode::ComponentNotFound;
            }
            script_commands::overlay_record_value(e, VIDEO_PLAYER_KEY, data);
            script_commands::push_world_command(move |world| {
                if let Some(vp) = world.get_component_mut::<VideoPlayer>(e) {
                    apply_component(vp, write);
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
        match world.get_component_mut::<VideoPlayer>(e) {
            Some(vp) => {
                apply_component(vp, write);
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
