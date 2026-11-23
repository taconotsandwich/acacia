use acacia_audio_core::PreparedResampleHistory;
use acacia_audio_device::command_capture::AudioCommandCapture;
use acacia_audio_device::command_capture::AudioCommandCaptureLog;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_mixer::command_capture::AudioCommandCaptureOptions;
use acacia_audio_mixer::command_capture::RecordedStreamEvent;
use acacia_audio_mixer::command_capture::RecordedStreamReadStatus;
use acacia_audio_mixer::input::drift::AudioInputDriftOptions;
use acacia_audio_mixer::voice::time_stretch::TimeStretchOptions;
use acacia_audio_mixer::voice::time_stretch::TimeStretchQuality;
use acacia_audio_mixer::{
    voice::stream::StreamingVoiceConsumer, voice::stream::streaming_voice,
    voice::stream::streaming_voice_with_latency,
};

use super::*;
use acacia_audio_mixer::command::VoiceGroupStorageInternal;
use acacia_audio_mixer::voice::stream::StreamingVoiceConsumerInternal;
use acacia_audio_mixer::voice::time_stretch::processor::PreparedTimeStretchInternal;

pub(super) fn start(id: u32, stream: StreamingVoiceConsumer) -> AudioCommand {
    let channels = stream.monitor().channels();
    AudioCommand::PlayStream {
        voice_id: VoiceId(id),
        stream,
        release: None,
        start: VoiceStart {
            resample_history: PreparedResampleHistory::new(
                channels,
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap(),
            ..Default::default()
        },
    }
}

pub(super) fn pcm(frames: usize, channels: usize) -> Vec<f32> {
    (0..frames * channels)
        .map(|index| (index as f32 * 0.14).sin() * 0.3)
        .collect()
}

pub(super) fn finish(mut run: Run, capture: AudioCommandCapture) -> AudioCommandCaptureLog {
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(log.status.missed_commands, 0, "{:?}", log.status);
    assert_eq!(log.status.missed_input_observations, 0);
    assert!(!log.status.pending_input_observations);
    let expected = std::mem::take(&mut run.samples);
    assert!(expected.iter().any(|value| value.abs() > 0.001));
    drop(run);
    assert_eq!(replay(log.clone(), &[1, 7, 239]), expected);
    assert_eq!(replay(log.clone(), &[4096]), expected);
    log
}

#[test]
fn command_capture_replays_external_pcm_readiness_underruns_flush_races_and_completion() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let (mut producer, consumer) = streaming_voice_with_latency(24000, 2, 20).unwrap();
    run.audio.try_send(start(41, consumer)).unwrap();
    run.render(11);
    producer.write_interleaved(&pcm(300, 2));
    producer.prime();
    run.render(197);
    run.audio
        .try_send(AudioCommand::SetVoicePan {
            voice_id: VoiceId(41),
            pan: -0.7,
        })
        .unwrap();
    run.audio
        .try_send(AudioCommand::SetVoicePlaybackRate {
            voice_id: VoiceId(41),
            playback_rate: 1.2,
        })
        .unwrap();
    run.render(803);
    producer.flush_with_test_hook(|| run.render(13));
    producer.write_interleaved(&pcm(390, 2));
    run.render(89);
    producer.finish();
    run.render(1301);
    drop(producer);
    let log = finish(run, capture);
    assert!(log.stream_observations.iter().any(|observation| matches!(
        observation.event,
        RecordedStreamEvent::Synchronize {
            changed: Some(true),
            ..
        }
    )));
    assert!(log.stream_observations.iter().any(|observation| matches!(
        observation.event,
        RecordedStreamEvent::Synchronize { changed: None, .. }
    )));
    assert!(log.stream_observations.iter().any(|observation| matches!(
        observation.event,
        RecordedStreamEvent::Pull {
            status: RecordedStreamReadStatus::Ended,
            ..
        }
    )));
}

#[test]
fn command_capture_replays_a_rejected_outro_stream_start() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let (mut producer, consumer) = streaming_voice(48000, 1).unwrap();
    let (_rejected_producer, rejected) = streaming_voice(48000, 1).unwrap();
    let (_release_producer, release) = streaming_voice(48000, 1).unwrap();
    producer.write_interleaved(&pcm(300, 1));
    run.audio.try_send(start(41, consumer)).unwrap();
    // An outro stream without a loop region to leave is rejected.
    let mut outro = start(42, rejected);
    let AudioCommand::PlayStream { release: slot, .. } = &mut outro else {
        unreachable!()
    };
    *slot = Some(release);
    run.audio.try_send(outro).unwrap();
    run.render(399);
    let log = finish(run, capture);
    // The render limits refuse the outro before it claims anything, so only
    // the first voice's stream is claimed, and replay needs no claim for the
    // refused stream or its release.
    let claims = log
        .stream_observations
        .iter()
        .filter(|observation| matches!(observation.event, RecordedStreamEvent::Claim { .. }))
        .count();
    assert_eq!(claims, 1);
}

#[test]
fn command_capture_replays_grouped_streams_after_both_producers_are_ready() {
    use acacia_audio_mixer::voice::group::GroupStart;
    use std::sync::Arc;
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let (mut first, a) = streaming_voice_with_latency(48000, 1, 10).unwrap();
    let (mut second, b) = streaming_voice_with_latency(24000, 1, 10).unwrap();
    let gate = Arc::new(
        GroupStart::new(
            vec![a.priming_signal(), b.priming_signal()],
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap(),
    );
    run.audio
        .try_send(AudioCommand::PlayGroup(
            acacia_audio_mixer::command::VoiceGroup {
                _storage: acacia_audio_mixer::command::VoiceGroup::reserve(2, &run.audio.memory())
                    .unwrap(),
                commands: vec![Some(start(31, a)), Some(start(32, b))].into_boxed_slice(),
                start: gate,
            },
        ))
        .unwrap();
    first.write_interleaved(&pcm(400, 1));
    first.prime();
    run.render(23);
    second.write_interleaved(&pcm(200, 1));
    second.prime();
    run.render(377);
    first.finish();
    second.finish();
    run.render(123);
    finish(run, capture);
}

#[test]
fn command_capture_replays_input_clock_drift_without_a_live_capture_device() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let (mut producer, consumer) =
        acacia_audio_mixer::voice::stream::buffer::streaming_voice_with_drift(
            24000,
            1,
            40,
            Some(AudioInputDriftOptions {
                response_seconds: 0.1,
                max_correction_ppm: 5000.0,
            }),
            None,
        )
        .unwrap();
    producer.prime();
    run.audio.try_send(start(11, consumer)).unwrap();
    for _ in 0..12 {
        producer.write_interleaved(&pcm(73, 1));
        run.render(64);
    }
    producer.finish();
    run.render(1300);
    let log = finish(run, capture);
    assert!(
        log.stream_observations
            .iter()
            .any(|observation| matches!(observation.event,
        RecordedStreamEvent::Rate { source_rate, result, .. } if source_rate != result))
    );
}

#[test]
fn command_capture_replays_stream_time_stretch_and_source_cursors() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let (mut producer, consumer) = streaming_voice(48000, 1).unwrap();
    producer.write_interleaved(&pcm(3000, 1));
    let mut command = start(11, consumer);
    let AudioCommand::PlayStream { start, .. } = &mut command else {
        panic!()
    };
    start.time_stretch = Some(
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
        .unwrap(),
    );
    run.audio.try_send(command).unwrap();
    run.render(777);
    run.audio
        .try_send(AudioCommand::PauseVoice {
            voice_id: VoiceId(11),
        })
        .unwrap();
    run.render(29);
    run.audio
        .try_send(AudioCommand::ResumeVoice {
            voice_id: VoiceId(11),
        })
        .unwrap();
    producer.finish();
    run.render(2701);
    let log = finish(run, capture);
    assert!(
        log.stream_observations
            .iter()
            .any(|observation| matches!(observation.event, RecordedStreamEvent::Cursor { .. }))
    );
}

#[test]
fn command_capture_replays_seek_replacement_readiness_and_release_streams() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let (mut first, consumer) = streaming_voice(48000, 1).unwrap();
    first.write_interleaved(&pcm(2000, 1));
    run.audio.try_send(start(11, consumer)).unwrap();
    run.render(113);
    let (mut next, stream) = streaming_voice_with_latency(48000, 1, 20).unwrap();
    let (mut tail, release) = streaming_voice_with_latency(48000, 1, 20).unwrap();
    run.audio
        .try_send(AudioCommand::ReplaceStream {
            voice_id: VoiceId(11),
            stream,
            release: Some(release),
            start_frame: 100,
            looping: true,
            loop_region: Some(100..200),
            offset_seconds: 0.5,
        })
        .unwrap();
    run.render(201);
    next.write_interleaved(&pcm(800, 1));
    next.prime();
    tail.write_interleaved(&pcm(300, 1));
    tail.prime();
    tail.finish();
    run.render(317);
    run.audio
        .try_send(AudioCommand::KeyOffVoice {
            voice_id: VoiceId(11),
        })
        .unwrap();
    run.render(701);
    finish(run, capture);
}

#[test]
fn command_capture_reports_stream_buffer_exhaustion_without_interrupting_playback() {
    let mut run = Run::new();
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_input_bytes: 256,
            ..Default::default()
        })
        .unwrap();
    let (mut producer, consumer) = streaming_voice(48000, 1).unwrap();
    producer.write_interleaved(&pcm(300, 1));
    run.audio.try_send(start(11, consumer)).unwrap();
    run.render(249);
    capture.stop();
    let log = capture.snapshot();
    assert!(run.samples.iter().any(|value| value.abs() > 0.001));
    assert!(log.status.missed_input_observations > 0);
    assert!(log.status.input_bytes <= 256);
    assert!(AudioCommandReplay::new(log, &acacia_audio_core::AudioMemory::default()).is_err());
}

#[test]
fn command_capture_does_not_extend_a_stopped_stream_recording_with_later_reads() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let (mut producer, consumer) = streaming_voice(48000, 1).unwrap();
    producer.write_interleaved(&pcm(300, 1));
    run.audio.try_send(start(11, consumer)).unwrap();
    run.render(127);
    capture.stop();
    let log = capture.snapshot();
    let expected = run.samples.clone();
    producer.flush();
    producer.write_interleaved(&pcm(400, 1));
    producer.finish();
    run.render(511);
    let later = capture.snapshot();
    assert_eq!(later.stream_observations, log.stream_observations);
    assert_eq!(replay(later, &[3, 101]), expected);
}

#[test]
fn command_capture_replay_rejects_missing_or_mismatched_stream_observations() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let (mut producer, consumer) = streaming_voice(48000, 1).unwrap();
    producer.write_interleaved(&pcm(300, 1));
    run.audio.try_send(start(11, consumer)).unwrap();
    run.render(127);
    let log = finish(run, capture);
    for change in 0..5 {
        let mut broken = log.clone();
        match change {
            0 => {
                broken.stream_observations.clear();
            }
            1 => {
                broken.stream_observations[0].event = RecordedStreamEvent::Primed { value: true };
            }
            2 => {
                let event = broken
                    .stream_observations
                    .iter_mut()
                    .find(|observation| {
                        matches!(observation.event, RecordedStreamEvent::Rate { .. })
                    })
                    .unwrap();
                let RecordedStreamEvent::Rate { dsp_sample, .. } = &mut event.event else {
                    panic!()
                };
                *dsp_sample += 1;
            }
            3 => {
                broken.stream_observations[0].stream = u64::MAX;
            }
            _ => {
                let mut extra = broken.stream_observations.last().unwrap().clone();
                extra.event = RecordedStreamEvent::Primed { value: true };
                broken.stream_observations.push(extra);
            }
        }
        if let Ok(mut replay) =
            AudioCommandReplay::new(broken, &acacia_audio_core::AudioMemory::default())
        {
            assert!(replay.render(&mut [0.0; 254]).is_err(), "change {change}");
            assert!(replay.render(&mut [0.0; 254]).is_err());
        }
    }
}

#[test]
fn command_capture_replays_a_concurrent_producer_flushing_during_render() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let (mut producer, consumer) = streaming_voice(48000, 2).unwrap();
    producer.write_interleaved(&pcm(1200, 2));
    run.audio.try_send(start(11, consumer)).unwrap();
    run.render(127);
    let running = AtomicBool::new(true);
    let started = std::sync::Barrier::new(2);
    let samples = pcm(1000, 2);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            started.wait();
            while running.load(Ordering::Acquire) {
                producer.flush();
                producer.write_interleaved(&samples);
                std::thread::yield_now();
            }
            producer.finish();
        });
        started.wait();
        for _ in 0..64 {
            run.render(127);
        }
        running.store(false, Ordering::Release);
    });
    run.render(1600);
    finish(run, capture);
}

#[test]
fn command_capture_failed_admission_does_not_attach_reads_to_an_old_recording() {
    let (audio, rx, mixer) = setup(1);
    let mut run = Run {
        audio,
        rx,
        mixer,
        samples: Vec::new(),
    };
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    begin(&run.rx, &mut run.mixer);
    run.audio
        .try_send(AudioCommand::SetMasterVolume { volume: 0.5 })
        .unwrap();
    let (mut producer, consumer) = streaming_voice(48000, 1).unwrap();
    producer.write_interleaved(&pcm(300, 1));
    let returned = run.audio.try_send(start(11, consumer)).unwrap_err();
    capture.stop();
    run.render(1);
    run.audio.try_send(returned).unwrap();
    run.render(200);
    assert!(run.samples.iter().any(|value| value.abs() > 0.001));
    assert!(capture.snapshot().stream_observations.is_empty());

    let mut run = Run::new();
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_payload_bytes: 256,
            ..Default::default()
        })
        .unwrap();
    let (mut producer, consumer) = streaming_voice(48000, 1).unwrap();
    producer.write_interleaved(&pcm(300, 1));
    run.audio.try_send(start(11, consumer)).unwrap();
    run.render(200);
    let log = capture.snapshot();
    assert_eq!(log.status.missed_commands, 1);
    assert!(log.stream_observations.is_empty());
    assert!(run.samples.iter().any(|value| value.abs() > 0.001));
}

#[test]
fn command_capture_preserves_external_sample_bits_through_json() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let (mut producer, consumer) = streaming_voice(48000, 1).unwrap();
    let mut samples = pcm(300, 1);
    let special = [
        0x7fc01234,
        f32::INFINITY.to_bits(),
        f32::NEG_INFINITY.to_bits(),
        (-0.0f32).to_bits(),
    ];
    for (sample, bits) in samples[50..54].iter_mut().zip(special) {
        *sample = f32::from_bits(bits);
    }
    producer.write_interleaved(&samples);
    producer.finish();
    run.audio.try_send(start(11, consumer)).unwrap();
    run.render(399);
    let log = finish(run, capture);
    for bits in special {
        assert!(
            log.stream_observations
                .iter()
                .any(|observation| matches!(&observation.event,
            RecordedStreamEvent::Pull { pcm_bits, .. } if pcm_bits.contains(&bits)))
        );
    }
}
