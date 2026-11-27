use acacia_audio::{AudioCommand, GranularOptions};
use acacia_audio_ffi::conversions::IntoFfi;
use acacia_audio_ffi::ffi_types::{FfiAudioGranularOptions, FfiAudioGranularStatus};
use acacia_audio_ffi::*;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{In, Out};
use acacia_scripting_core::assets::release_asset_handle;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::support::kept;

/// Start a granular voice over `handle` with default play options, no
/// spatializer and no preset.
fn play(handle: u64, granular: In<'_, FfiAudioGranularOptions>, out: Out<'_, u32>) -> StatusCode {
    // SAFETY: the spatializer name, the markers and the curve are null with zero lengths.
    unsafe {
        acacia_audio_play_granular(
            handle,
            granular,
            None,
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
}

#[test]
fn granular_ffi_roundtrips_preserves_failed_updates_and_owns_source_pcm() {
    let (mut world, rx) = super::support::audio_world_with_queue_capacity(1);
    rx.try_iter().for_each(drop);
    let (mut id, mut handle, mut voice) = ([0; 16], 0, 0);
    let options: FfiAudioGranularOptions = GranularOptions::default().into_ffi();
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_audio_clip_generated(
                0,
                440.0,
                1.0,
                48_000,
                Out::from(&mut id),
                Out::from(&mut handle)
            ),
            StatusCode::Ok
        );
        assert_eq!(
            play(handle, Some(&options), Out::from(&mut voice)),
            StatusCode::Ok
        );
        release_asset_handle(handle).unwrap();
        let updated = FfiAudioGranularOptions {
            playback_rate: -1.0,
            pan_spread: 0.5,
            envelope: 3,
            ..options
        };
        assert_eq!(
            acacia_audio_voice_set_granular(voice, Some(&updated)),
            StatusCode::PoolFull
        );
        let mut actual = options;
        assert_eq!(
            acacia_audio_voice_get_granular(voice, Out::from(&mut actual)),
            StatusCode::Ok
        );
        assert_eq!(actual.playback_rate, 1.0);
        let start = rx.recv().unwrap();
        assert!(matches!(&start, AudioCommand::PlayGranular { .. }));
        assert_eq!(
            acacia_audio_voice_set_granular(voice, Some(&updated)),
            StatusCode::Ok
        );
        let update = rx.recv().unwrap();
        assert_eq!(
            acacia_audio_voice_get_granular(voice, Out::from(&mut actual)),
            StatusCode::Ok
        );
        assert_eq!(
            (actual.playback_rate, actual.pan_spread, actual.envelope),
            (-1.0, 0.5, 3)
        );
        assert_eq!(
            acacia_audio_voice_seek_granular(voice, 0.5, 0.0),
            StatusCode::Ok
        );
        let seek = rx.recv().unwrap();
        #[cfg(feature = "test-support")]
        {
            let mut mixer = acacia_audio_mixer::mixer::state::MixerEngine::new_from_config(
                &acacia_audio::AudioConfig::default(),
            );
            for command in [start, update, seek] {
                mixer.apply_command(command).unwrap();
            }
            let mut output = [0.0; 256];
            mixer.render(&mut output, 128, 2, 48000);
            assert!(output.iter().any(|v| v.abs() > 0.001));
            let mut status = FfiAudioGranularStatus {
                playhead_seconds: 0.0,
                dropped_grains: 0,
                active_grains: 0,
                reserved: 0,
            };
            assert_eq!(
                acacia_audio_voice_get_granular_status(voice, Out::from(&mut status)),
                StatusCode::Ok
            );
            assert_eq!(status.active_grains, 1);
            assert!((status.playhead_seconds - (0.5 - 128.0 / 48000.0)).abs() < 1e-8);
        }
        #[cfg(not(feature = "test-support"))]
        drop((start, update, seek));
        for invalid in [
            FfiAudioGranularOptions {
                max_grains: 0,
                ..options
            },
            FfiAudioGranularOptions {
                max_grains: 32,
                ..options
            },
            FfiAudioGranularOptions {
                envelope: 4,
                ..options
            },
            FfiAudioGranularOptions {
                looping: 2,
                ..options
            },
            FfiAudioGranularOptions {
                grain_seconds: f32::NAN,
                ..options
            },
        ] {
            assert_eq!(
                acacia_audio_voice_set_granular(voice, Some(&invalid)),
                StatusCode::InvalidArgument
            );
        }
        assert_eq!(
            acacia_audio_voice_seek_granular(voice, 1.1, 0.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_get_granular(voice, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_get_granular_status(voice, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_set_granular(voice, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            play(handle, Some(&options), Out::from(&mut voice)),
            StatusCode::InvalidArgument
        );
        assert!(rx.is_empty());
    })
    .expect("no world is bound");
    assert_eq!(
        kept(options, |out| acacia_audio_voice_get_granular(voice, out)),
        (StatusCode::InternalError, options)
    );
    assert_eq!(std::mem::size_of::<FfiAudioGranularOptions>(), 56);
    assert_eq!(std::mem::size_of::<FfiAudioGranularStatus>(), 24);
}
