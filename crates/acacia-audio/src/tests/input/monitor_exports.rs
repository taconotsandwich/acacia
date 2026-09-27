//! The microphone monitor exports over a world holding a capture on the
//! test ring and a state whose commands land on a receiver.

use acacia_ecs::world::World;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use crossbeam_channel::Receiver;

use super::exports::{capturing_world, monitor_with};
use super::*;
use crate::command::AudioCommand;
use crate::config::AudioConfig;
use crate::ffi::{
    acacia_audio_input_get_monitor_voice, acacia_audio_input_is_capturing,
    acacia_audio_input_monitor, acacia_audio_input_stop, acacia_audio_input_stop_monitor,
};
use crate::state::AudioState;
use crate::{BusId, Fade, FadeShape, VoiceId};

fn monitor_voice(session: u64) -> Option<u32> {
    let mut voice = 0;
    match acacia_audio_input_get_monitor_voice(session, Out::from(&mut voice)) {
        1 => Some(voice),
        0 => None,
        other => panic!("the monitor voice read gave {other}"),
    }
}

/// A mono capture next to a state whose commands land on the receiver.
fn monitored_world() -> (World, CaptureWriter, Receiver<AudioCommand>, u64) {
    let (mut world, writer, session) = capturing_world(1);
    let (sender, commands) = crossbeam_channel::bounded(8);
    world.insert_resource(AudioState::new(sender, &AudioConfig::default()));
    (world, writer, commands, session)
}

#[test]
fn a_monitor_plays_the_capture_and_stops_behind_its_fade() {
    let (mut world, _writer, commands, session) = monitored_world();
    enter_world(&mut world, |_| {
        assert_eq!(monitor_voice(session), None);

        let mut voice = 0;
        assert_eq!(
            acacia_audio_input_monitor(
                session,
                0,
                0.5,
                200,
                100,
                2,
                20,
                1000.0,
                2.0,
                Out::from(&mut voice)
            ),
            StatusCode::Ok
        );
        let Ok(AudioCommand::PlayStream {
            voice_id, start, ..
        }) = commands.try_recv()
        else {
            panic!("the monitor did not play a stream");
        };
        assert_eq!(voice_id, VoiceId(voice));
        assert_eq!(
            (start.bus, start.volume, start.priority),
            (BusId(0), 0.5, 200)
        );
        assert_eq!(
            start.fade_in,
            Fade {
                seconds: 0.1,
                shape: FadeShape::EaseOut,
            }
        );
        assert_eq!(monitor_voice(session), Some(voice));

        assert_eq!(
            acacia_audio_input_stop_monitor(session, 250, 0),
            StatusCode::Ok
        );
        let Ok(AudioCommand::StopVoice { voice_id, fade }) = commands.try_recv() else {
            panic!("the monitor voice did not stop");
        };
        assert_eq!(voice_id, VoiceId(voice));
        assert_eq!(
            fade,
            Fade {
                seconds: 0.25,
                shape: FadeShape::Linear,
            }
        );
        assert_eq!(monitor_voice(session), None);
        assert_eq!(
            acacia_audio_input_is_capturing(session),
            1,
            "the capture keeps running"
        );
        assert_eq!(
            acacia_audio_input_stop_monitor(session, 0, 0),
            StatusCode::Ok
        );
        assert!(commands.try_recv().is_err(), "no monitor stops nothing");
    })
    .expect("no world is bound");
}

#[test]
fn a_monitor_is_refused_before_anything_reaches_the_mixer() {
    let (mut world, _writer, commands, session) = monitored_world();
    enter_world(&mut world, |_| {
        let mut voice = u32::MAX;

        assert_eq!(
            acacia_audio_input_monitor(session, 0, 1.0, 128, 0, 0, 20, 1000.0, 2.0, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer");
        for (volume, fade_shape, latency_ms, error) in [
            (
                1.0,
                9,
                20,
                "invalid audio parameter fade shape: must be in 0..=3",
            ),
            (
                1.0,
                0,
                0,
                "invalid audio parameter latency_ms: must be longer than zero",
            ),
            (
                f32::NAN,
                0,
                20,
                "invalid audio parameter volume: must be non-negative and finite",
            ),
        ] {
            assert_eq!(
                monitor_with(session, volume, fade_shape, latency_ms, &mut voice),
                StatusCode::InvalidArgument
            );
            assert_eq!(peek_last_error(), error);
        }
        assert_eq!(
            acacia_audio_input_stop_monitor(session, 0, 9),
            StatusCode::InvalidArgument
        );
        assert_eq!(voice, u32::MAX, "no voice was written");
        assert_eq!(monitor_voice(session), None);

        assert_eq!(acacia_audio_input_stop(session), StatusCode::Ok);
        assert_eq!(
            monitor_with(session, 1.0, 0, 20, &mut voice),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            peek_last_error(),
            "invalid audio parameter input: is not capturing"
        );
        assert!(commands.try_recv().is_err(), "nothing reached the mixer");
    })
    .expect("no world is bound");
}
