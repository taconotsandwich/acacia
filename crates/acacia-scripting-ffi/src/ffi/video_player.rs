//! C FFI for the in-world `VideoPlayer` component (acacia_video::VideoPlayer).
//!
//! Mirrors the `AudioSource3D` pattern: a POD get/set for the transport
//! (looping / speed / render mode / desired state, plus read-only time /
//! length / frame metadata / dimensions / state), the clip assigned by a loaded
//! asset handle, and one-shot time/frame seeks.
//! Bulk writes honor the script-command deferral via the generic value overlay,
//! exactly like `audio_source3d_set`.

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::script_commands;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::FfiVideoEvent;
use acacia_scripting_core::FfiVideoPlayer;
use acacia_scripting_core::StatusCode;

use acacia_video::{
    PlaybackState, VideoClip, VideoEventKind, VideoPlayer, VideoRenderMode, VideoState,
    WorldVideoTextures,
};

use crate::ffi::asset::typed_asset_handle;

/// Generic-overlay key for deferred `VideoPlayer` transport writes.
const VIDEO_PLAYER_KEY: &str = "acacia.video_player.value";

const COMPONENT_NAME: &str = "VideoPlayer";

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
    assert!(std::mem::size_of::<FfiVideoEvent>() == 16);
    assert!(std::mem::offset_of!(FfiVideoEvent, entity) == 0);
    assert!(std::mem::offset_of!(FfiVideoEvent, dom_index) == 8);
    assert!(std::mem::offset_of!(FfiVideoEvent, event_type) == 12);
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
        2 => Some(VideoRenderMode::CameraNearPlane),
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
        set_last_error("VideoPlayer.render_mode must be 0, 1, or 2");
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

#[no_mangle]
pub unsafe extern "C" fn acacia_video_player_set_clip(
    entity: FfiEntity,
    asset_handle: u64,
) -> StatusCode {
    let Some(handle) = typed_asset_handle::<VideoClip>(asset_handle) else {
        set_last_error("asset handle is not a VideoClip");
        return StatusCode::InvalidArgument;
    };
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<VideoPlayer>(e) {
            Some(vp) => {
                vp.set_clip(handle);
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

#[no_mangle]
pub unsafe extern "C" fn acacia_video_player_clear_clip(entity: FfiEntity) -> StatusCode {
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<VideoPlayer>(e) {
            Some(vp) => {
                vp.clear_clip();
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

fn event_type(kind: &VideoEventKind) -> u8 {
    match kind {
        VideoEventKind::Started => 0,
        VideoEventKind::Ended => 1,
        VideoEventKind::Looped => 2,
        VideoEventKind::Error(_) => 3,
    }
}

/// Drain queued video lifecycle events.
///
/// `out_events` must point to `out_capacity` writable events when capacity is
/// greater than zero. The function drains the events it copies.
#[no_mangle]
pub unsafe extern "C" fn acacia_video_events_read(
    out_events: *mut FfiVideoEvent,
    out_capacity: i32,
) -> i32 {
    if out_capacity < 0 || (out_events.is_null() && out_capacity > 0) {
        set_last_error("invalid video event output buffer");
        return -1;
    }
    if out_capacity == 0 {
        return 0;
    }

    with_world_mut(|world| {
        let Some(state) = world.get_resource_mut::<VideoState>() else {
            return 0;
        };
        let count = (out_capacity as usize).min(state.events.len());
        for (index, event) in state.events.drain(0..count).enumerate() {
            let ffi = FfiVideoEvent {
                entity: FfiEntity::from(event.entity).0,
                dom_index: event.dom_index,
                event_type: event_type(&event.kind),
            };
            unsafe {
                out_events.add(index).write(ffi);
            }
        }
        count as i32
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        -1
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_ecs::world::World;
    use acacia_gpu::{Tex2DRegistry, TextureStore};
    use acacia_loader::{Handle, UntypedHandle};
    use acacia_material::MaterialStore;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_video::{VideoCodec, VideoFrame};

    use crate::ffi::asset::{alloc_asset_handle, release_asset_handle};

    fn ffi_entity(world: &mut World) -> (acacia_core::Entity, FfiEntity) {
        let e = world.spawn();
        world.insert(e, VideoPlayer::new());
        (e, FfiEntity::from(e))
    }

    fn default_ffi_player() -> FfiVideoPlayer {
        FfiVideoPlayer {
            time: 0.0,
            length: 0.0,
            texture: 0,
            speed: 1.0,
            frame_rate: 0.0,
            frame: 0,
            frame_count: 0,
            width: 0,
            height: 0,
            looping: 0,
            render_mode: 0,
            desired_state: 0,
            state: 0,
            has_clip: 0,
            is_prepared: 0,
        }
    }

    fn two_frame_clip_handle() -> Handle<VideoClip> {
        let handle = Handle::<VideoClip>::new(AssetId::new());
        assert!(handle.set_loading());
        assert!(handle.set_loaded(VideoClip {
            frames: vec![
                VideoFrame {
                    rgba: vec![255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255,],
                    width: 2,
                    height: 2,
                    pts: 0.0,
                    duration: 0.1,
                },
                VideoFrame {
                    rgba: vec![0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255,],
                    width: 2,
                    height: 2,
                    pts: 0.1,
                    duration: 0.1,
                },
            ]
            .into(),
            width: 2,
            height: 2,
            frame_rate: 10.0,
            duration: 0.2,
            codec: VideoCodec::Gif,
            audio: None,
        }));
        handle
    }

    fn insert_video_resources(world: &mut World) {
        world.insert_resource(Tex2DRegistry::new());
        world.insert_resource(TextureStore::new());
        world.insert_resource(MaterialStore::new());
        world.insert_resource(VideoState::new());
        world.insert_resource(WorldVideoTextures::new());
    }

    #[test]
    fn get_set_roundtrip_transport() {
        let mut world = World::new();
        let (_e, fe) = ffi_entity(&mut world);
        set_world_ptr(&mut world);

        // Write looping + speed + render mode + playing.
        let data = FfiVideoPlayer {
            time: 0.0,
            length: 0.0,
            texture: 0,
            speed: 2.0,
            frame_rate: 0.0,
            frame: 0,
            frame_count: 0,
            width: 0,
            height: 0,
            looping: 1,
            render_mode: 2,   // CameraNearPlane
            desired_state: 1, // Playing
            state: 0,
            has_clip: 0,
            is_prepared: 0,
        };
        unsafe {
            assert_eq!(acacia_video_player_set(fe, &data), StatusCode::Ok);
        }

        let mut out = FfiVideoPlayer {
            time: 0.0,
            length: 0.0,
            texture: 0,
            speed: 0.0,
            frame_rate: 0.0,
            frame: 0,
            frame_count: 0,
            width: 0,
            height: 0,
            looping: 0,
            render_mode: 0,
            desired_state: 0,
            state: 0,
            has_clip: 0,
            is_prepared: 0,
        };
        unsafe {
            assert_eq!(acacia_video_player_get(fe, &mut out), StatusCode::Ok);
        }
        assert_eq!(out.looping, 1);
        assert_eq!(out.speed, 2.0);
        assert_eq!(
            out.render_mode, 2,
            "render mode round-trips (CameraNearPlane)"
        );
        assert_eq!(out.desired_state, 1);
        assert_eq!(out.frame, 0);
        assert_eq!(out.frame_count, 0);
        assert_eq!(out.frame_rate, 0.0);
        assert_eq!(out.width, 0);
        assert_eq!(out.height, 0);
        assert_eq!(out.has_clip, 0, "no clip assigned yet");
        assert_eq!(out.is_prepared, 0, "no decoded clip assigned yet");
        assert_eq!(
            out.texture, 0,
            "no runtime texture without a clip/system tick"
        );

        clear_world_ptr();
    }

    #[test]
    fn seek_sets_pending_on_component() {
        let mut world = World::new();
        let (e, fe) = ffi_entity(&mut world);
        set_world_ptr(&mut world);
        unsafe {
            assert_eq!(acacia_video_player_seek(fe, 1.5), StatusCode::Ok);
        }
        clear_world_ptr();
        assert_eq!(
            world.get_component::<VideoPlayer>(e).unwrap().pending_seek,
            Some(1.5)
        );
    }

    #[test]
    fn set_rejects_invalid_transport_values() {
        let mut world = World::new();
        let (e, fe) = ffi_entity(&mut world);
        set_world_ptr(&mut world);

        let mut data = default_ffi_player();
        for invalid in [
            FfiVideoPlayer { looping: 2, ..data },
            FfiVideoPlayer {
                speed: -0.1,
                ..data
            },
            FfiVideoPlayer {
                render_mode: 99,
                ..data
            },
            FfiVideoPlayer {
                desired_state: 99,
                ..data
            },
        ] {
            unsafe {
                assert_eq!(
                    acacia_video_player_set(fe, &invalid),
                    StatusCode::InvalidArgument
                );
            }
        }

        data.looping = 1;
        data.speed = 1.5;
        data.render_mode = 1;
        data.desired_state = 1;
        unsafe {
            assert_eq!(acacia_video_player_set(fe, &data), StatusCode::Ok);
        }

        clear_world_ptr();
        let vp = world.get_component::<VideoPlayer>(e).unwrap();
        assert!(vp.looping);
        assert_eq!(vp.speed, 1.5);
        assert_eq!(vp.render_mode, VideoRenderMode::ApiOnly);
        assert_eq!(vp.desired_state, PlaybackState::Playing);
    }

    #[test]
    fn seek_frame_sets_pending_frame_on_component() {
        let mut world = World::new();
        let (e, fe) = ffi_entity(&mut world);
        set_world_ptr(&mut world);
        unsafe {
            assert_eq!(acacia_video_player_seek_frame(fe, 7), StatusCode::Ok);
        }
        clear_world_ptr();
        assert_eq!(
            world
                .get_component::<VideoPlayer>(e)
                .unwrap()
                .pending_seek_frame,
            Some(7)
        );
    }

    #[test]
    fn get_on_missing_component_errors() {
        let mut world = World::new();
        let e = world.spawn(); // no VideoPlayer
        let fe = FfiEntity::from(e);
        set_world_ptr(&mut world);
        let mut out = FfiVideoPlayer {
            time: 0.0,
            length: 0.0,
            texture: 0,
            speed: 0.0,
            frame_rate: 0.0,
            frame: 0,
            frame_count: 0,
            width: 0,
            height: 0,
            looping: 0,
            render_mode: 0,
            desired_state: 0,
            state: 0,
            has_clip: 0,
            is_prepared: 0,
        };
        unsafe {
            assert_eq!(
                acacia_video_player_get(fe, &mut out),
                StatusCode::ComponentNotFound
            );
        }
        clear_world_ptr();
    }

    #[test]
    fn video_events_read_drains_lifecycle_events() {
        let mut world = World::new();
        let e = world.spawn();
        world.insert_resource(VideoState::new());
        world
            .get_resource_mut::<VideoState>()
            .unwrap()
            .events
            .push(acacia_video::VideoEvent {
                entity: e,
                dom_index: 12,
                kind: VideoEventKind::Looped,
            });
        set_world_ptr(&mut world);

        let mut out = [FfiVideoEvent {
            entity: 0,
            dom_index: 0,
            event_type: 0,
        }];
        let count = unsafe { acacia_video_events_read(out.as_mut_ptr(), out.len() as i32) };
        assert_eq!(count, 1);
        assert_eq!(out[0].entity, FfiEntity::from(e).0);
        assert_eq!(out[0].dom_index, 12);
        assert_eq!(out[0].event_type, 2);
        assert_eq!(
            unsafe { acacia_video_events_read(out.as_mut_ptr(), out.len() as i32) },
            0,
            "events are drained"
        );

        clear_world_ptr();
    }

    #[test]
    fn ffi_set_clip_transport_world_tick_and_readback_end_to_end() {
        let mut world = World::new();
        insert_video_resources(&mut world);
        let (entity, fe) = ffi_entity(&mut world);

        let clip_handle = two_frame_clip_handle();
        let ffi_asset = alloc_asset_handle(UntypedHandle::from_typed(&clip_handle));

        set_world_ptr(&mut world);
        unsafe {
            assert_eq!(acacia_video_player_set_clip(fe, ffi_asset), StatusCode::Ok);
        }
        let mut data = default_ffi_player();
        data.render_mode = VideoRenderMode::ApiOnly as u8;
        data.desired_state = PlaybackState::Playing as u8;
        unsafe {
            assert_eq!(acacia_video_player_set(fe, &data), StatusCode::Ok);
            assert_eq!(acacia_video_player_seek_frame(fe, 1), StatusCode::Ok);
        }
        clear_world_ptr();

        acacia_video::video_world_system(&mut world);

        set_world_ptr(&mut world);
        let mut out = default_ffi_player();
        unsafe {
            assert_eq!(acacia_video_player_get(fe, &mut out), StatusCode::Ok);
        }
        let mut events = [FfiVideoEvent {
            entity: 0,
            dom_index: 0,
            event_type: 255,
        }];
        let event_count =
            unsafe { acacia_video_events_read(events.as_mut_ptr(), events.len() as i32) };
        clear_world_ptr();

        assert_eq!(out.has_clip, 1);
        assert_eq!(out.is_prepared, 1);
        assert_eq!(out.render_mode, VideoRenderMode::ApiOnly as u8);
        assert_eq!(out.desired_state, PlaybackState::Playing as u8);
        assert_eq!(out.state, PlaybackState::Playing as u8);
        assert_eq!(out.frame, 1);
        assert_eq!(out.frame_count, 2);
        assert_eq!(out.width, 2);
        assert_eq!(out.height, 2);
        assert!((out.frame_rate - 10.0).abs() < f32::EPSILON);
        assert!((out.length - 0.2).abs() < 1e-6);
        assert!((out.time - 0.1).abs() < 1e-6);
        assert_ne!(out.texture, 0, "world tick produced a runtime texture");

        assert_eq!(event_count, 1);
        assert_eq!(events[0].entity, FfiEntity::from(entity).0);
        assert_eq!(events[0].dom_index, 0);
        assert_eq!(events[0].event_type, 0, "Playing emitted Started");

        let rt = world
            .get_resource::<WorldVideoTextures>()
            .unwrap()
            .texture_for(entity)
            .expect("video texture is queryable from the world seam");
        let pixels = world
            .get_resource::<Tex2DRegistry>()
            .unwrap()
            .get_pixels(rt)
            .expect("runtime texture stores uploaded pixels");
        assert_eq!(&pixels[0..4], &[0, 0, 255, 255]);

        assert_eq!(release_asset_handle(ffi_asset), StatusCode::Ok);
    }
}
