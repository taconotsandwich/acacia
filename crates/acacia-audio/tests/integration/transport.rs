//! Voice transport: the commands seek, loop and scheduled-stop calls send for
//! a playing voice, and the checks that refuse bad input before anything is
//! sent.

use std::sync::Arc;

use acacia_audio::ffi::{
    FFI_ERROR_BOOL, acacia_audio_voice_get_loop_region, acacia_audio_voice_get_looping,
    acacia_audio_voice_seek, acacia_audio_voice_set_loop_region, acacia_audio_voice_set_looping,
    acacia_audio_voice_stop_at,
};
use acacia_audio::{AudioClip, AudioCommand, AudioState, Fade, PlayOptions, VoiceId};
use acacia_ecs::world::World;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use crossbeam_channel::Receiver;

use super::support::voice_world;

/// A world with one second of a mono 48 kHz clip playing; its play command
/// is already drained.
fn playing_voice() -> (World, Receiver<AudioCommand>, u32) {
    let (mut world, rx) = voice_world();
    let data: Arc<[f32]> = vec![0.0f32; 48_000].into();
    let clip = AudioClip::buffered(data, 48_000, 1, 48_000, 1.0);
    let voice = world
        .resource_mut::<AudioState>()
        .play(&clip, &PlayOptions::default())
        .unwrap();
    while rx.try_recv().is_ok() {}
    (world, rx, voice.0)
}

/// The loop region the voice reports, `None` for 0; a failed read panics.
fn loop_region(voice: u32) -> Option<(u64, u64)> {
    let (mut start, mut end) = (0, 0);
    match acacia_audio_voice_get_loop_region(voice, Out::from(&mut start), Out::from(&mut end)) {
        1 => Some((start, end)),
        0 => None,
        other => panic!("loop region read failed with {other}"),
    }
}

fn next_loop(rx: &Receiver<AudioCommand>) -> (bool, Option<std::ops::Range<u64>>) {
    match rx.try_recv().expect("a loop command") {
        AudioCommand::SetVoiceLoop {
            looping,
            loop_region,
            ..
        } => (looping, loop_region),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn seek_sends_the_clip_frame_and_refuses_bad_positions() {
    let (mut world, rx, voice) = playing_voice();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_voice_seek(voice, 0.25), StatusCode::Ok);
        let AudioCommand::SeekVoice { voice_id, frame } = rx.try_recv().unwrap() else {
            panic!("expected a seek command");
        };
        assert_eq!((voice_id, frame), (VoiceId(voice), 12_000));

        for seconds in [-1.0, f32::NAN, f32::INFINITY, 2.0] {
            assert_eq!(
                acacia_audio_voice_seek(voice, seconds),
                StatusCode::InvalidArgument
            );
        }
        assert_eq!(
            acacia_audio_voice_seek(999, 0.0),
            StatusCode::InvalidArgument
        );
        assert!(rx.is_empty());
    })
    .expect("no world is bound");
}

#[test]
fn loop_region_and_looping_cross_as_the_rust_calls_do() {
    let (mut world, rx, voice) = playing_voice();
    enter_world(&mut world, |_| {
        assert_eq!(loop_region(voice), None);
        assert_eq!(acacia_audio_voice_get_looping(voice), 0);

        assert_eq!(
            acacia_audio_voice_set_loop_region(voice, 1, 100, 200),
            StatusCode::Ok
        );
        assert_eq!(next_loop(&rx), (true, Some(100..200)));
        assert_eq!(loop_region(voice), Some((100, 200)));
        assert_eq!(acacia_audio_voice_get_looping(voice), 1);

        // Looping off keeps the region, as `set_looping` does in Rust.
        assert_eq!(acacia_audio_voice_set_looping(voice, 0), StatusCode::Ok);
        assert_eq!(next_loop(&rx), (false, Some(100..200)));
        assert_eq!(acacia_audio_voice_get_looping(voice), 0);
        assert_eq!(loop_region(voice), Some((100, 200)));

        // No region clears it; start and end are then ignored.
        assert_eq!(
            acacia_audio_voice_set_loop_region(voice, 0, 7, 3),
            StatusCode::Ok
        );
        assert_eq!(next_loop(&rx), (false, None));
        assert_eq!(loop_region(voice), None);

        for (start, end) in [(200, 100), (100, 100), (0, 48_001)] {
            assert_eq!(
                acacia_audio_voice_set_loop_region(voice, 1, start, end),
                StatusCode::InvalidArgument
            );
        }
        assert_eq!(
            acacia_audio_voice_set_loop_region(voice, 2, 0, 10),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_set_looping(voice, 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_set_looping(999, 1),
            StatusCode::InvalidArgument
        );
        assert!(rx.is_empty());

        let mut end = 0;
        assert_eq!(
            acacia_audio_voice_get_loop_region(voice, Out::null(), Out::from(&mut end)),
            -1
        );
        assert_eq!(peek_last_error(), "start: null pointer");
        // An unknown voice has no region and does not loop, as in Rust.
        assert_eq!(loop_region(999), None);
        assert_eq!(acacia_audio_voice_get_looping(999), 0);
    })
    .expect("no world is bound");
}

#[test]
fn stop_at_sends_the_sample_and_the_resolved_fade() {
    let (mut world, rx, voice) = playing_voice();
    enter_world(&mut world, |_| {
        let at = (1_u64 << 40) + 7;
        assert_eq!(
            acacia_audio_voice_stop_at(voice, 0, at, 100, 2),
            StatusCode::Ok
        );
        let AudioCommand::StopVoiceAt {
            voice_id,
            at: dsp_sample,
            fade,
        } = rx.try_recv().unwrap()
        else {
            panic!("expected a scheduled stop");
        };
        assert_eq!((voice_id, dsp_sample.dsp_sample()), (VoiceId(voice), at));
        assert_eq!(fade, Fade::ease_out(0.1));

        assert_eq!(
            acacia_audio_voice_stop_at(voice, 0, at, 100, 4),
            StatusCode::InvalidArgument
        );
        assert!(rx.is_empty());
    })
    .expect("no world is bound");
}

#[test]
fn every_transport_call_fails_without_a_world() {
    let (mut start, mut end) = (0, 0);

    assert_eq!(acacia_audio_voice_seek(1, 0.0), StatusCode::InternalError);
    assert_eq!(
        acacia_audio_voice_set_loop_region(1, 1, 0, 10),
        StatusCode::InternalError
    );
    assert_eq!(
        acacia_audio_voice_get_loop_region(1, Out::from(&mut start), Out::from(&mut end)),
        -1
    );
    assert_eq!(
        acacia_audio_voice_set_looping(1, 1),
        StatusCode::InternalError
    );
    assert_eq!(acacia_audio_voice_get_looping(1), FFI_ERROR_BOOL);
    assert_eq!(
        acacia_audio_voice_stop_at(1, 0, 0, 0, 0),
        StatusCode::InternalError
    );
}
