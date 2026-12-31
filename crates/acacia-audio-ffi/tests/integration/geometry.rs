use super::support::{audio_world, make_audio_handle, written};
use acacia_audio_ffi::ffi_types::FfiAudioGeometryOcclusionOptions;
use acacia_audio_ffi::*;
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::assets::release_asset_handle;
use acacia_scripting_core::ffi::world_ptr::enter_world;

fn options() -> FfiAudioGeometryOcclusionOptions {
    FfiAudioGeometryOcclusionOptions {
        occlusion: 0.8,
        obstruction: 0.2,
        query_interval_seconds: 0.25,
        layer_mask: 1 << 31,
        dimension: if cfg!(feature = "physics-3d") { 3 } else { 2 },
        include_triggers: 1,
        surface_materials: 1,
    }
}

/// The voice `acacia_audio_play` starts for `asset` at x = 1.
fn play_at(asset: u64) -> Result<u32, StatusCode> {
    let options = FfiAudioPlayOptions {
        flags: 1 << 18,
        placement: acacia_audio_ffi::ffi_types::FfiAudioPlacement {
            x: 1.0,
            kind: acacia_audio_ffi::device::placement::PLACEMENT_AT_3D,
            ..Default::default()
        },
        ..Default::default()
    };
    written(|out| {
        // SAFETY: the spatializer name, the markers and the curve are null with zero lengths.
        unsafe {
            acacia_audio_play(
                asset,
                Some(&options),
                std::ptr::null(),
                0,
                None,
                std::ptr::null(),
                0,
                None,
                None,
                None,
                std::ptr::null(),
                0,
                out,
            )
        }
    })
}

/// Read the geometry occlusion of `voice` into `value` and the status, checked,
/// blocked and present flags.
fn read_geometry(voice: u32, value: &mut FfiAudioGeometryOcclusionOptions, flags: &mut [u8; 4]) -> StatusCode {
    let [status, checked, blocked, present] = flags;
    acacia_audio_voice_get_geometry_occlusion(
        voice,
        Out::from(value),
        Out::from(status),
        Out::from(checked),
        Out::from(blocked),
        Out::from(present),
    )
}

#[test]
fn geometry_occlusion_ffi_validates_disabled_state_and_preserves_failed_outputs() {
    let (mut world, rx) = audio_world();
    rx.try_iter().for_each(drop);
    enter_world(&mut world, |_| {
        let asset = make_audio_handle();
        let mut flags = [99; 4];
        let mut value = options();
        let voice = play_at(asset).unwrap();
        rx.recv().unwrap();
        assert_eq!(read_geometry(voice, &mut value, &mut flags), StatusCode::Ok);
        assert_eq!(flags, [0, 0, 0, 0]);
        for invalid in [
            FfiAudioGeometryOcclusionOptions {
                dimension: 4,
                ..options()
            },
            FfiAudioGeometryOcclusionOptions {
                include_triggers: 2,
                ..options()
            },
            FfiAudioGeometryOcclusionOptions {
                surface_materials: 2,
                ..options()
            },
            FfiAudioGeometryOcclusionOptions {
                occlusion: f32::NAN,
                ..options()
            },
            FfiAudioGeometryOcclusionOptions {
                query_interval_seconds: -1.0,
                ..options()
            },
        ] {
            assert_eq!(
                acacia_audio_voice_set_geometry_occlusion(voice, Some(&invalid)),
                StatusCode::InvalidArgument
            );
        }
        let before = value;
        assert_ne!(read_geometry(u32::MAX, &mut value, &mut flags), StatusCode::Ok);
        assert_eq!(value, before);
        assert_eq!(flags, [0, 0, 0, 0]);
        let [_, checked, blocked, present] = &mut flags;
        assert_eq!(
            acacia_audio_voice_get_geometry_occlusion(
                voice,
                Out::from(&mut value),
                Out::null(),
                Out::from(checked),
                Out::from(blocked),
                Out::from(present),
            ),
            StatusCode::InvalidArgument
        );
        if !cfg!(any(feature = "physics-2d", feature = "physics-3d")) {
            assert_eq!(
                acacia_audio_voice_set_geometry_occlusion(voice, Some(&options())),
                StatusCode::InvalidArgument
            );
        }
        assert!(rx.is_empty());
        release_asset_handle(asset).unwrap();
    })
    .expect("no world is bound");
}

#[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
#[test]
fn geometry_occlusion_ffi_round_trips_options_and_rolls_back_failed_disable() {
    let (mut world, rx) = super::support::audio_world_with_queue_capacity(1);
    rx.try_iter().for_each(drop);
    enter_world(&mut world, |_| {
        let asset = make_audio_handle();
        let mut flags = [99; 4];
        let mut copied = options();
        let voice = play_at(asset).unwrap();
        rx.recv().unwrap();
        assert_eq!(
            acacia_audio_voice_set_geometry_occlusion(voice, Some(&options())),
            StatusCode::Ok
        );
        assert_eq!(read_geometry(voice, &mut copied, &mut flags), StatusCode::Ok);
        assert_eq!(copied, options());
        assert_eq!(flags, [0, 0, 0, 1]);
        assert_eq!(
            acacia_audio_voice_set_listener_occlusion(voice, 7, 1, 0.8, 0.2),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_voice_set_geometry_occlusion(voice, None),
            StatusCode::PoolFull
        );
        assert_eq!(read_geometry(voice, &mut copied, &mut flags), StatusCode::Ok);
        assert_eq!((flags[3], copied), (1, options()));
        rx.recv().unwrap();
        assert_eq!(acacia_audio_voice_set_geometry_occlusion(voice, None), StatusCode::Ok);
        assert!(matches!(
            rx.recv().unwrap(),
            acacia_audio::AudioCommand::SetVoiceListenerOcclusions { occlusion, .. }
                if occlusion.iter().all(Option::is_none)
        ));
        assert_eq!(read_geometry(voice, &mut copied, &mut flags), StatusCode::Ok);
        assert_eq!(flags[3], 0);
        release_asset_handle(asset).unwrap();
    })
    .expect("no world is bound");
}
