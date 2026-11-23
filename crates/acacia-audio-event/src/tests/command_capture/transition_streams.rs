use acacia_audio_core::PreparedResampleHistory;
use acacia_audio_device::command_capture::AudioCommandCaptureLog;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_device::command_capture::RecordedAudioCommand;
use acacia_audio_device::command_capture::RecordedSource;
use acacia_audio_mixer::command_capture::RecordedStream;
use acacia_audio_mixer::command_capture::RecordedStreamEvent;
use acacia_audio_mixer::event::TransitionLatePolicy;
use acacia_audio_mixer::voice::time_stretch::TimeStretchOptions;
use acacia_audio_mixer::voice::time_stretch::TimeStretchQuality;
use acacia_audio_mixer::{
    voice::stream::StreamingVoiceConsumer, voice::stream::streaming_voice,
    voice::stream::streaming_voice_with_latency,
};

use super::*;
use super::{
    streams::{finish, pcm},
    transitions::old_voice,
};
use acacia_audio_mixer::command::VoiceTransitionStorageInternal;
use acacia_audio_mixer::command::transition::ActiveVoiceInternal;
use acacia_audio_mixer::event::transition_status::TransitionProgress;
use acacia_audio_mixer::voice::stream::StreamingVoiceConsumerInternal;
use acacia_audio_mixer::voice::time_stretch::processor::PreparedTimeStretchInternal;
use acacia_audio_mixer::{
    command::VoiceTransition,
    mixer::state::{ActiveVoice, VoiceSampleSource},
    voice::group::GroupStart,
};
use std::sync::Arc;

pub(super) fn transition(
    old: VoiceId,
    stream: StreamingVoiceConsumer,
    release: Option<StreamingVoiceConsumer>,
    mut options: VoiceStart,
) -> Box<VoiceTransition> {
    let start = Arc::new(
        GroupStart::new(
            vec![stream.priming_signal()],
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap(),
    );
    let at = 60;
    options.start_at = Some(at.into());
    options.resample_history = PreparedResampleHistory::new(
        stream.monitor().channels(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let voice = ActiveVoice::from_prepared(
        AudioCommand::PlayStream {
            voice_id: VoiceId(90),
            stream,
            release,
            start: options,
        },
        48000,
    )
    .unwrap();
    Box::new(VoiceTransition {
        _storage: VoiceTransition::reserve(1, 1, &acacia_audio_core::AudioMemory::default())
            .unwrap(),
        voices: vec![Some(voice)].into_boxed_slice(),
        old: Box::new([old]),
        progress: Arc::new(
            TransitionProgress::new(
                Arc::clone(&start),
                at,
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap(),
        ),
        start,
        at,
        fade_at: None,
        fade_ready: false,
        fade: Fade::linear(8.0 / 48000.0),
        late_policy: TransitionLatePolicy::WaitForReady,
        overlap: false,
        bridge: None,
        rate: 48000,
        stopping: false,
    })
}

fn recorded_stream(log: &mut AudioCommandCaptureLog) -> &mut RecordedStream {
    let transition = log
        .commands
        .iter_mut()
        .find_map(|record| match &mut record.command {
            RecordedAudioCommand::Transition { transition } => Some(transition),
            _ => None,
        })
        .unwrap();
    let RecordedSource::Stream { stream, .. } = &mut transition.voices[0].playback.source else {
        panic!("stream transition")
    };
    stream
}

#[test]
fn command_capture_replays_preclaimed_transition_streams_with_late_pcm_and_flushes() {
    for policy in [
        TransitionLatePolicy::WaitForReady,
        TransitionLatePolicy::KeepDeadline,
    ] {
        for overlap in [false, true] {
            let mut run = Run::new();
            let capture = run.audio.capture_commands(Default::default()).unwrap();
            let old = old_voice(&mut run);
            run.render(17);
            let (mut producer, consumer) = streaming_voice_with_latency(24000, 2, 20).unwrap();
            producer.flush();
            let mut next = transition(
                old,
                consumer,
                None,
                VoiceStart {
                    pan: -0.4,
                    fade_in: Fade::s_curve(17.0 / 48000.0),
                    ..Default::default()
                },
            );
            next.overlap = overlap;
            next.late_policy = policy;
            run.audio
                .try_send(AudioCommand::TransitionGroup(next))
                .unwrap();
            run.render(111);
            producer.write_interleaved(&pcm(300, 2));
            producer.prime();
            run.render(251);
            run.render(611);
            producer.flush_with_test_hook(|| run.render(19));
            producer.write_interleaved(&pcm(390, 2));
            producer.finish();
            run.render(1501);
            drop(producer);
            let mut log = finish(run, capture);
            assert!(recorded_stream(&mut log).claimed_cursor.unwrap().generation > 1);
            assert!(
                log.stream_observations
                    .iter()
                    .any(|entry| matches!(entry.event, RecordedStreamEvent::Pull { .. }))
            );
            assert!(
                !log.stream_observations
                    .iter()
                    .any(|entry| matches!(entry.event, RecordedStreamEvent::Claim { .. }))
            );
        }
    }
}

#[test]
fn command_capture_replays_transition_stream_claimed_during_a_flush() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let old = old_voice(&mut run);
    let (mut producer, consumer) = streaming_voice(48000, 1).unwrap();
    let mut next = None;
    producer.flush_with_test_hook(|| {
        next = Some(transition(old, consumer, None, VoiceStart::default()));
    });
    run.audio
        .try_send(AudioCommand::TransitionGroup(next.unwrap()))
        .unwrap();
    producer.write_interleaved(&pcm(300, 1));
    producer.finish();
    run.render(711);
    drop(producer);
    let mut log = finish(run, capture);
    assert_eq!(
        recorded_stream(&mut log).claimed_cursor.unwrap().generation,
        0
    );
}

#[test]
fn command_capture_replays_transition_loop_release_and_time_stretch_after_pause() {
    for stretched in [false, true] {
        let mut run = Run::new();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        let old = old_voice(&mut run);
        let (mut producer, consumer) = streaming_voice(24000, 1).unwrap();
        let (mut tail, release) = streaming_voice(24000, 1).unwrap();
        producer.write_interleaved(&pcm(900, 1));
        tail.write_interleaved(&vec![-0.25; 900]);
        tail.finish();
        let options = VoiceStart {
            start_frame: 100,
            looping: true,
            loop_region: Some(100..200),
            playback_rate: 1.2,
            time_stretch: stretched.then(|| {
                acacia_audio_mixer::voice::time_stretch::PreparedTimeStretch::new(
                    TimeStretchOptions {
                        tempo: 0.8,
                        transpose_semitones: 2.0,
                        quality: TimeStretchQuality::LowLatency,
                    },
                    1,
                    48000,
                    &acacia_audio_core::AudioMemory::default(),
                )
                .unwrap()
            }),
            ..Default::default()
        };
        let next = transition(old, consumer, Some(release), options);
        run.audio
            .try_send(AudioCommand::TransitionGroup(next))
            .unwrap();
        run.render(213);
        run.audio.pause(VoiceId(90)).unwrap();
        run.render(39);
        run.audio.resume(VoiceId(90)).unwrap();
        run.audio.key_off(VoiceId(90)).unwrap();
        run.render(3501);
        drop(producer);
        drop(tail);
        let mut log = finish(run, capture);
        let primary = recorded_stream(&mut log).id;
        assert!(
            log.stream_observations
                .iter()
                .any(|entry| entry.stream != primary
                    && matches!(entry.event, RecordedStreamEvent::Pull { .. }))
        );
    }
}

#[test]
fn command_capture_replays_cancelled_and_rejected_preclaimed_stream_transitions() {
    for mode in 0..4 {
        let mut run = Run::new();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        let old = old_voice(&mut run);
        let (producer, consumer) = streaming_voice(48000, 1).unwrap();
        let mut next = transition(old, consumer, None, VoiceStart::default());
        let progress = Arc::clone(&next.progress);
        if mode == 3 {
            next.rate = 44100;
        }
        run.audio
            .try_send(AudioCommand::TransitionGroup(next))
            .unwrap();
        if mode == 0 {
            assert!(progress.try_cancel());
        }
        run.render(51);
        if mode == 1 {
            assert!(progress.try_cancel());
        }
        if mode == 2 {
            capture.stop();
        }
        run.render(197);
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(log.status.unavailable, 0);
        assert!(log.stream_observations.is_empty());
        let expected = if mode == 2 {
            &run.samples[..102]
        } else {
            &run.samples
        };
        assert_eq!(replay(log, &[11, 59]), expected);
        drop(producer);
    }
}

#[test]
fn command_capture_transition_stream_replay_rejects_missing_claim_and_invalid_generation() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let old = old_voice(&mut run);
    let (mut producer, consumer) = streaming_voice(48000, 1).unwrap();
    producer.write_interleaved(&pcm(300, 1));
    producer.finish();
    run.audio
        .try_send(AudioCommand::TransitionGroup(transition(
            old,
            consumer,
            None,
            VoiceStart::default(),
        )))
        .unwrap();
    run.render(511);
    let log = finish(run, capture);
    let mut broken = log.clone();
    recorded_stream(&mut broken).claimed_cursor = None;
    assert!(AudioCommandReplay::new(broken, &acacia_audio_core::AudioMemory::default()).is_err());
    let mut broken = log;
    recorded_stream(&mut broken)
        .claimed_cursor
        .as_mut()
        .unwrap()
        .generation = 1 << 62;
    assert!(AudioCommandReplay::new(broken, &acacia_audio_core::AudioMemory::default()).is_err());
}

#[test]
fn command_capture_prepared_stream_admission_failure_detaches_the_read_recorder() {
    let (audio, rx, mixer) = setup(1);
    let mut run = Run {
        audio,
        rx,
        mixer,
        samples: Vec::new(),
    };
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    begin(&run.rx, &mut run.mixer);
    let old = old_voice(&mut run);
    let (mut producer, consumer) = streaming_voice(48000, 1).unwrap();
    producer.write_interleaved(&pcm(300, 1));
    producer.finish();
    let next = transition(old, consumer, None, VoiceStart::default());
    let returned = run
        .audio
        .try_send(AudioCommand::TransitionGroup(next))
        .unwrap_err();
    capture.stop();
    run.render(17);
    run.audio.try_send(returned).unwrap();
    run.render(511);
    assert!(capture.snapshot().stream_observations.is_empty());
    assert!(run.samples[120..].iter().any(|sample| *sample < 0.0));
}

#[test]
fn command_capture_preserves_an_already_read_transition_stream() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let old = old_voice(&mut run);
    let (mut producer, consumer) = streaming_voice(48000, 1).unwrap();
    producer.write_interleaved(&pcm(500, 1));
    producer.finish();
    let mut next = transition(old, consumer, None, VoiceStart::default());
    let VoiceSampleSource::Stream(stream) = &mut next.voices[0].as_mut().unwrap().sample_source
    else {
        panic!("stream")
    };
    stream.pull_resample_input(10);
    stream.discard_resample_input(10);
    run.audio
        .try_send(AudioCommand::TransitionGroup(next))
        .unwrap();
    run.render(711);
    assert!(run.samples[120..].iter().any(|sample| *sample < 0.0));
    let log = finish(run, capture);
    assert_eq!(log.status.unavailable, 0);
    assert!(!log.stream_observations.is_empty());
}
