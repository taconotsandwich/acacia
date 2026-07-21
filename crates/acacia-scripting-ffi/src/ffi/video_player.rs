//! C FFI for the in-world `VideoPlayer` component (acacia_video::VideoPlayer).
//!
//! Mirrors the `AudioSource3D` pattern: a POD get/set for the transport
//! (looping / speed / render mode / desired state, plus read-only time /
//! length / frame metadata / dimensions / state), the clip assigned by a loaded
//! asset handle, and one-shot time/frame seeks.
//! Bulk writes honor the script-command deferral via the generic value overlay,
//! exactly like `audio_source3d_set`.

const COMPONENT_NAME: &str = "VideoPlayer";

mod clip;
mod component;
mod control;
mod events;
pub use clip::{acacia_video_player_clear_clip, acacia_video_player_set_clip};
pub use component::{acacia_video_player_get, acacia_video_player_set};
pub use control::{acacia_video_player_seek, acacia_video_player_seek_frame};
pub use events::acacia_video_events_read;

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_ecs::world::World;
    use acacia_gpu::{Tex2DRegistry, TextureStore};
    use acacia_loader::{Handle, UntypedHandle};
    use acacia_material::MaterialStore;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::FfiVideoEvent;
    use acacia_scripting_core::{FfiEntity, FfiVideoPlayer, StatusCode};
    use acacia_video::{
        PlaybackState, VideoClip, VideoCodec, VideoEventKind, VideoFrame, VideoPlayer,
        VideoRenderMode, VideoSource, VideoState, WorldVideoTextures,
    };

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
        let frames = vec![
            VideoFrame {
                rgba: vec![
                    255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255,
                ],
                width: 2,
                height: 2,
                pts: 0.0,
                duration: 0.1,
            },
            VideoFrame {
                rgba: vec![
                    0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255,
                ],
                width: 2,
                height: 2,
                pts: 0.1,
                duration: 0.1,
            },
        ];
        assert!(handle.set_loaded(VideoClip {
            frame_count: frames.len(),
            source: VideoSource::Eager(frames.into()),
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
            render_mode: 1,   // ApiOnly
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
        assert_eq!(out.render_mode, 1, "render mode round-trips (ApiOnly)");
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
