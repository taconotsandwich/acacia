//! The microphone monitor exports over a world holding a capture on the
//! test ring and a state whose commands land on a receiver.

use crate::ffi_types::{
    FfiAudioConcurrencyGroup, FfiAudioConcurrencyOptions, FfiAudioPcmStreamOptions,
};
use acacia_audio_clock::Fade;
use acacia_audio_clock::FadeShape;
use acacia_ecs::world::World;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use crossbeam_channel::Receiver;

use super::exports::{RATE, capturing_world, monitor_with};
use super::*;
use crate::device::{
    input::{
        acacia_audio_input_get_monitor_voice, acacia_audio_input_is_capturing,
        acacia_audio_input_monitor, acacia_audio_input_stop, acacia_audio_input_stop_monitor,
    },
    pcm_stream::{acacia_audio_pcm_stream_open, acacia_audio_pcm_stream_release},
    voice::acacia_audio_voice_stop,
};
use acacia_audio_core::{BusId, VoiceId};
use acacia_audio_device::AudioState;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::{
    event::concurrency::ConcurrencyRule, event::concurrency::ConcurrencySettings,
};
use acacia_audio_pcm::managed::ManagedSubscriptions;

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
        // SAFETY: no concurrency options are passed, so no group is read.
        let status = unsafe {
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
                None,
                Out::from(&mut voice),
            )
        };
        assert_eq!(status, StatusCode::Ok);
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

        // SAFETY: no concurrency options are passed, so no group is read.
        let status = unsafe {
            acacia_audio_input_monitor(
                session,
                0,
                1.0,
                128,
                0,
                0,
                20,
                1000.0,
                2.0,
                None,
                Out::null(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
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

/// Opens a mono PCM stream at the capture rate under `concurrency`.
fn open_pcm(
    concurrency: &FfiAudioConcurrencyOptions,
    stream: &mut u64,
    voice: &mut u32,
) -> StatusCode {
    let options = FfiAudioPcmStreamOptions {
        sample_rate: RATE,
        latency_ms: 20,
        bus: 0,
        volume: 1.0,
        fade_in_seconds: 0.0,
        channels: 1,
        priority: 128,
        fade_shape: 0,
    };
    // SAFETY: the test's concurrency options name one group of five readable
    // bytes.
    unsafe {
        acacia_audio_pcm_stream_open(
            Some(&options),
            Some(concurrency),
            None,
            Out::from(stream),
            Out::from(voice),
        )
    }
}

#[test]
fn monitor_and_pcm_exports_share_groups_owners_and_protection() {
    let (mut world, _writer, commands, session) = monitored_world();
    world.insert_resource(ManagedSubscriptions::default());
    world
        .resource_mut::<AudioState>()
        .configure_concurrency(
            "input",
            ConcurrencySettings {
                rule: ConcurrencyRule::StopOldest,
                limit_to_owner: true,
                ..Default::default()
            },
        )
        .unwrap();
    let group = FfiAudioConcurrencyGroup {
        name: b"input".as_ptr(),
        length: 5,
    };
    let monitor_options = FfiAudioConcurrencyOptions {
        groups: &group,
        group_count: 1,
        owner: u64::MAX,
        protect_from_stealing: 1,
    };
    enter_world(&mut world, |_| {
        let mut monitored = u32::MAX;
        // SAFETY: the options name one group of five readable bytes.
        let status = unsafe {
            acacia_audio_input_monitor(
                session,
                0,
                1.0,
                128,
                0,
                0,
                20,
                1000.0,
                2.0,
                Some(&monitor_options),
                Out::from(&mut monitored),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert!(matches!(
            commands.try_recv(),
            Ok(AudioCommand::PlayStream { .. })
        ));
        let mut concurrency = FfiAudioConcurrencyOptions {
            owner: 0,
            protect_from_stealing: 0,
            ..monitor_options
        };
        let (mut stream, mut voice) = (0, u32::MAX);
        assert_eq!(
            open_pcm(&concurrency, &mut stream, &mut voice),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_voice_stop(voice, 0, 0), StatusCode::Ok);
        assert_eq!(acacia_audio_pcm_stream_release(stream), StatusCode::Ok);
        while commands.try_recv().is_ok() {}

        concurrency.owner = u64::MAX;
        let sentinel = (stream, voice);
        assert_eq!(
            open_pcm(&concurrency, &mut stream, &mut voice),
            StatusCode::InvalidArgument
        );
        assert_eq!((stream, voice), sentinel);
        assert!(commands.is_empty());
        assert_eq!(monitor_voice(session), Some(monitored));
        assert_eq!(
            acacia_audio_input_stop_monitor(session, 0, 0),
            StatusCode::Ok
        );
        assert_eq!(
            open_pcm(&concurrency, &mut stream, &mut voice),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_pcm_stream_release(stream), StatusCode::Ok);
        assert_eq!(acacia_audio_input_is_capturing(session), 1);
    })
    .expect("no world is bound");
}
