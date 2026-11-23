use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_device::command_capture::RecordedSource;
use acacia_audio_mixer::command_capture::AudioCheckpointStatus;
use acacia_audio_mixer::command_capture::RecordedStreamEvent;
use acacia_audio_mixer::command_capture::RecordedStreamRoute;
use acacia_audio_mixer::input::drift::AudioInputDriftOptions;
use acacia_audio_mixer::voice::time_stretch::TimeStretchOptions;
use acacia_audio_mixer::voice::time_stretch::TimeStretchQuality;
use acacia_audio_mixer::{
    voice::stream::streaming_voice, voice::stream::streaming_voice_with_latency,
};

use super::streams::{finish, pcm, start};
use super::*;
use acacia_audio_mixer::voice::time_stretch::processor::PreparedTimeStretchInternal;

#[test]
fn command_capture_checkpoint_preserves_stream_lookahead_flushes_underruns_and_end_state() {
    for channels in [1, 2, 9, 64] {
        for ended in [false, true] {
            let mut run = Run::new();
            let (mut producer, consumer) =
                streaming_voice_with_latency(24000, channels, 20).unwrap();
            let mut data = pcm(300, usize::from(channels));
            data[27] = f32::from_bits(0x7fc01234);
            producer.write_interleaved(&data);
            producer.prime();
            if ended {
                producer.finish();
            }
            let mut command = start(41, consumer);
            if let AudioCommand::PlayStream { start, .. } = &mut command {
                start.playback_rate = 0.731;
            }
            run.audio.try_send(command).unwrap();
            run.render(37);
            assert!(producer.try_resize_buffer(960).unwrap());
            run.render(17);
            let capture = run.audio.capture_commands(Default::default()).unwrap();
            run.samples.clear();
            assert!(producer.try_resize_buffer(1920).unwrap());
            run.render(19);
            run.audio
                .try_send(AudioCommand::SetVoicePlaybackRate {
                    voice_id: VoiceId(41),
                    playback_rate: 1.319,
                })
                .unwrap();
            run.render(913);
            if !ended {
                producer.flush_with_test_hook(|| run.render(13));
                producer.write_interleaved(&pcm(390, usize::from(channels)));
                run.render(31);
                producer.finish();
                run.render(1017);
            }
            let log = finish(run, capture);
            assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
            let initial = &log
                .checkpoint
                .as_ref()
                .unwrap()
                .active
                .iter()
                .flatten()
                .next()
                .unwrap()
                .voice;
            assert!(initial.source_snapshot.is_some());
            assert!(!initial.resample_history_bits.is_empty());
        }
    }
}

#[test]
fn command_capture_replays_a_stream_grown_before_claim_and_again_while_playing() {
    let mut run = Run::new();
    let (mut producer, stream) = streaming_voice_with_latency(24000, 2, 20).unwrap();
    assert!(producer.try_resize_buffer(960).unwrap());
    assert_eq!(producer.write_interleaved(&pcm(700, 2)), 700);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.audio.try_send(start(41, stream)).unwrap();
    run.render(71);
    assert!(producer.try_resize_buffer(1920).unwrap());
    producer.write_interleaved(&pcm(300, 2));
    producer.finish();
    run.render(2401);
    finish(run, capture);
}

#[test]
fn command_capture_checkpoint_preserves_unprimed_scheduled_and_paused_streams() {
    for scheduled in [false, true] {
        let mut run = Run::new();
        let (mut producer, consumer) = streaming_voice_with_latency(24000, 2, 20).unwrap();
        let mut command = start(41, consumer);
        if let AudioCommand::PlayStream { start, .. } = &mut command {
            start.start_at = scheduled.then(|| 211.into());
        }
        run.audio.try_send(command).unwrap();
        run.render(37);
        run.audio
            .try_send(AudioCommand::PauseVoice {
                voice_id: VoiceId(41),
            })
            .unwrap();
        run.render(19);
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(31);
        producer.write_interleaved(&pcm(300, 2));
        producer.prime();
        run.audio
            .try_send(AudioCommand::ResumeVoice {
                voice_id: VoiceId(41),
            })
            .unwrap();
        run.render(217);
        producer.finish();
        run.render(709);
        assert_eq!(
            finish(run, capture).status.checkpoint,
            AudioCheckpointStatus::Ready
        );
    }
}

#[test]
fn command_capture_checkpoint_preserves_release_streams_before_key_off() {
    let mut run = Run::new();
    let (mut producer, stream) = streaming_voice(48000, 1).unwrap();
    let (mut tail, release) = streaming_voice(48000, 1).unwrap();
    producer.write_interleaved(&pcm(1500, 1));
    tail.write_interleaved(&pcm(701, 1));
    tail.finish();
    run.audio
        .try_send(AudioCommand::PlayStream {
            voice_id: VoiceId(41),
            stream,
            release: Some(release),
            start: VoiceStart {
                looping: true,
                loop_region: Some(100..200),
                ..Default::default()
            },
        })
        .unwrap();
    run.render(317);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(71);
    run.audio
        .try_send(AudioCommand::KeyOffVoice {
            voice_id: VoiceId(41),
        })
        .unwrap();
    run.render(1307);
    let log = finish(run, capture);
    assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
    assert!(
        log.checkpoint
            .as_ref()
            .unwrap()
            .active
            .iter()
            .flatten()
            .next()
            .unwrap()
            .voice
            .release_snapshot
            .is_some()
    );
}

#[test]
fn command_capture_checkpoint_records_existing_drift_correction() {
    let mut run = Run::new();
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
    run.audio.try_send(start(41, consumer)).unwrap();
    for _ in 0..19 {
        producer.write_interleaved(&pcm(73, 1));
        run.render(64);
    }
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    for _ in 0..13 {
        producer.write_interleaved(&pcm(39, 1));
        run.render(64);
    }
    producer.finish();
    run.render(2117);
    let log = finish(run, capture);
    assert!(log.stream_observations.iter().any(|value| matches!(value.event, RecordedStreamEvent::Rate { source_rate, result, .. } if source_rate != result)));
}

#[test]
fn command_capture_checkpoint_replaces_old_stream_recordings_without_callback_reclamation() {
    let mut run = Run::new();
    let (mut producer, consumer) = streaming_voice(48000, 1).unwrap();
    producer.write_interleaved(&pcm(1300, 1));
    run.audio.try_send(start(41, consumer)).unwrap();
    run.render(113);
    for _ in 0..3 {
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(71);
        run.render(79);
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
        assert_eq!(replay(log.clone(), &[1, 17, 223]), run.samples);
        drop(capture);
        run.render(13);
        producer.write_interleaved(&pcm(200, 1));
    }
}

#[test]
fn command_capture_checkpoint_handles_a_producer_flushing_at_the_capture_boundary() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let mut run = Run::new();
    let (mut producer, consumer) = streaming_voice(48000, 2).unwrap();
    producer.write_interleaved(&pcm(2000, 2));
    run.audio.try_send(start(41, consumer)).unwrap();
    run.render(1117);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    let running = AtomicBool::new(true);
    let barrier = std::sync::Barrier::new(2);
    let data = pcm(1000, 2);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            barrier.wait();
            while running.load(Ordering::Acquire) {
                producer.flush();
                producer.write_interleaved(&data);
                std::thread::yield_now();
            }
            producer.finish();
        });
        barrier.wait();
        for _ in 0..31 {
            run.render(127);
        }
        running.store(false, Ordering::Release);
    });
    run.render(1301);
    assert_eq!(
        finish(run, capture).status.checkpoint,
        AudioCheckpointStatus::Ready
    );
}

#[test]
fn command_capture_checkpoint_rejects_incomplete_stream_history() {
    let mut run = Run::new();
    let (mut producer, consumer) = streaming_voice(48000, 1).unwrap();
    producer.write_interleaved(&pcm(300, 1));
    run.audio.try_send(start(41, consumer)).unwrap();
    run.render(113);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(37);
    let log = finish(run, capture);
    for fault in 0..5 {
        let mut invalid = log.clone();
        let initial = &mut invalid
            .checkpoint
            .as_mut()
            .unwrap()
            .active
            .iter_mut()
            .flatten()
            .next()
            .unwrap()
            .voice;
        match fault {
            0 => initial.source_snapshot = None,
            1 => {
                initial.source_snapshot.as_mut().unwrap().pop();
            }
            2 => initial.source_snapshot.as_mut().unwrap()[0] = 0,
            3 => initial.release_snapshot = initial.source_snapshot.clone(),
            4 => {
                if let RecordedSource::Stream { stream, .. } = &mut initial.playback.source {
                    stream.capacity_frames += 1;
                }
            }
            _ => unreachable!(),
        }
        assert!(
            AudioCommandReplay::new(invalid, &acacia_audio_core::AudioMemory::default()).is_err(),
            "fault {fault}"
        );
    }
}

#[test]
fn command_capture_checkpoint_preserves_stream_time_stretch_history_and_release_routes() {
    for release_at_boundary in [false, true] {
        let mut run = Run::new();
        let (mut producer, stream) = streaming_voice(48000, 1).unwrap();
        let (mut tail, release) = streaming_voice(48000, 1).unwrap();
        producer.write_interleaved(&pcm(3000, 1));
        tail.write_interleaved(&pcm(3000, 1));
        producer.finish();
        tail.finish();
        run.audio
            .try_send(AudioCommand::PlayStream {
                voice_id: VoiceId(41),
                stream,
                release: Some(release),
                start: VoiceStart {
                    looping: true,
                    loop_region: Some(100..2000),
                    time_stretch: Some(
                        acacia_audio_mixer::voice::time_stretch::PreparedTimeStretch::new(
                            TimeStretchOptions {
                                tempo: 0.713,
                                transpose_semitones: 2.317,
                                quality: TimeStretchQuality::LowLatency,
                            },
                            1,
                            48000,
                            &acacia_audio_core::AudioMemory::default(),
                        )
                        .unwrap(),
                    ),
                    ..Default::default()
                },
            })
            .unwrap();
        run.render(1777);
        if release_at_boundary {
            run.audio
                .try_send(AudioCommand::KeyOffVoice {
                    voice_id: VoiceId(41),
                })
                .unwrap();
            run.render(2017);
        }
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(217);
        if !release_at_boundary {
            run.audio
                .try_send(AudioCommand::KeyOffVoice {
                    voice_id: VoiceId(41),
                })
                .unwrap();
        }
        run.render(3731);
        let log = finish(run, capture);
        assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
        let routes = log
            .checkpoint
            .as_ref()
            .unwrap()
            .active
            .iter()
            .flatten()
            .next()
            .unwrap()
            .voice
            .stream_routes;
        assert!(routes.iter().any(Option::is_some));
        if release_at_boundary {
            assert!(routes.iter().all(Option::is_some));
        }
        for fault in 0..2 {
            let mut invalid = log.clone();
            let voice = &mut invalid
                .checkpoint
                .as_mut()
                .unwrap()
                .active
                .iter_mut()
                .flatten()
                .next()
                .unwrap()
                .voice;
            if fault == 0 {
                voice.stream_routes = [Some(RecordedStreamRoute::Source); 2];
            } else if let RecordedSource::Stream { release, .. } = &mut voice.playback.source {
                *release = None;
                voice.release_snapshot = None;
                voice.stream_routes = [Some(RecordedStreamRoute::Release), None];
            }
            assert!(
                AudioCommandReplay::new(invalid, &acacia_audio_core::AudioMemory::default())
                    .is_err()
            );
        }
    }
}
