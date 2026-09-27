use acacia_audio::AudioCommand;
use acacia_audio::ffi::*;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::assets::release_asset_handle;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::support::{audio_world_with_queue_capacity, play};

#[test]
fn tape_ffi_keeps_target_on_queue_failure_and_rejects_bad_controls() {
    let (mut world, rx) = audio_world_with_queue_capacity(1);
    rx.try_iter().for_each(drop);
    let (mut id, mut handle) = ([0; 16], 0);
    let voice = enter_world(&mut world, |_| {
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
        let voice = play(handle, None).unwrap();
        assert_eq!(
            acacia_audio_voice_set_tape_speed(voice, 0.0, 1.0, 3),
            StatusCode::PoolFull
        );
        assert_eq!(acacia_audio_voice_get_tape_speed(voice), 1.0);
        drop(rx.recv().unwrap());
        assert_eq!(
            acacia_audio_voice_set_tape_speed(voice, 0.0, 1.0, 3),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_voice_get_tape_speed(voice), 0.0);
        assert!(
            matches!(rx.recv().unwrap(), AudioCommand::SetVoiceTapeSpeed { speed: 0.0, ramp, .. }
            if ramp.seconds == 1.0 && ramp.shape == acacia_audio::FadeShape::SCurve)
        );
        for (speed, seconds, shape) in [
            (2.0, 1.0, 0),
            (f32::NAN, 1.0, 0),
            (0.0, -1.0, 0),
            (0.0, 1.0, 4),
        ] {
            assert_eq!(
                acacia_audio_voice_set_tape_speed(voice, speed, seconds, shape),
                StatusCode::InvalidArgument
            );
        }
        assert_eq!(acacia_audio_voice_get_tape_speed(voice), 0.0);
        assert!(acacia_audio_voice_get_tape_speed(999).is_nan());
        assert!(rx.is_empty());
        release_asset_handle(handle).unwrap();
        voice
    })
    .expect("no world is bound");
    assert!(acacia_audio_voice_get_tape_speed(voice).is_nan());
    assert_eq!(
        acacia_audio_voice_set_tape_speed(voice, 1.0, 1.0, 0),
        StatusCode::InternalError
    );
}
