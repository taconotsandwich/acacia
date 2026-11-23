use acacia_audio_core::channels::Speaker;
use acacia_audio_core::channels::SpeakerLayout;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::clip::AudioClipData;
use acacia_audio_device::AudioMixer;
use acacia_audio_device::command_capture::AudioCommandCaptureLog;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_device::command_capture::RecordedAudioCommand;
use acacia_audio_mixer::command_capture::AudioCheckpointStatus;
use acacia_audio_mixer::command_capture::AudioCommandCaptureOptions;
use acacia_audio_mixer::command_capture::RecordedAnalyzerDefinition;
use acacia_audio_mixer::command_capture::RecordedAnalyzerEvent;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::input::timestamp::AudioPcmRead;
use acacia_audio_mixer::pcm::AudioPcmFormat;
use acacia_audio_mixer::pcm::recording::AudioRecording;
use acacia_audio_mixer::pcm::recording::AudioRecordingOptions;
use acacia_audio_mixer::pcm::recording::AudioRecordingStatus;
use acacia_audio_mixer::state::options::PlayOptions;

use super::*;

fn samples(clip: &AudioClip) -> &[f32] {
    let AudioClipData::Buffer(samples) = &clip.data else {
        panic!()
    };
    samples
}

fn start(run: &mut Run, frames: u32) -> AudioRecording {
    let voice = run
        .audio
        .play(
            &clip(),
            &PlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    run.audio
        .start_voice_recording(voice, AudioRecordingOptions { max_frames: frames })
        .unwrap()
}

fn replay_finished(
    log: AudioCommandCaptureLog,
    expected: &[f32],
    chunk: usize,
) -> (AudioCommandReplay, Vec<u64>) {
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(log.status.missed_input_observations, 0);
    let ids = log
        .checkpoint
        .as_ref()
        .unwrap()
        .analyzers()
        .map(|analyzer| analyzer.id)
        .chain(
            log.commands
                .iter()
                .filter_map(|record| match &record.command {
                    RecordedAudioCommand::Analyzer { command } => {
                        command.analyzer.as_ref().map(|analyzer| analyzer.id)
                    }
                    _ => None,
                }),
        )
        .collect::<Vec<_>>();
    let encoded = serde_json::to_vec(&log).unwrap();
    let mut replay = AudioCommandReplay::new(
        serde_json::from_slice(&encoded).unwrap(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    assert!(replay.take_recording(ids[0]).is_err());
    let mut pcm = Vec::new();
    while !replay.is_finished() {
        let mut output = vec![0.0; chunk * 2];
        let frames = replay.render(&mut output).unwrap();
        pcm.extend_from_slice(&output[..frames * 2]);
    }
    assert_eq!(pcm, expected);
    (replay, ids)
}

#[test]
fn command_capture_replays_bus_and_voice_recordings_pauses_limits_layout_and_stops() {
    let layout = SpeakerLayout::new(vec![Speaker::FrontRight, Speaker::FrontLeft]).unwrap();
    let config = AudioConfig {
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        mix_layout: Some(layout.clone()),
        ..Default::default()
    };
    let mut run = Run::configured(config.clone());
    let mut mixer = AudioMixer::new(&run.audio, &config).unwrap();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let voice = start(&mut run, 200);
    let bus = mixer
        .start_recording(BusId(0), AudioRecordingOptions { max_frames: 80 })
        .unwrap();
    run.render(37);
    voice.set_paused(true).unwrap();
    run.render(29);
    voice.set_paused(false).unwrap();
    bus.set_paused(true).unwrap();
    run.render(23);
    bus.set_paused(false).unwrap();
    run.audio.set_paused(true).unwrap();
    run.render(13);
    run.audio.set_paused(false).unwrap();
    run.mixer
        .clock
        .set_replay_sample(run.mixer.clock.current_samples() + 99);
    run.render(17);
    run.render(97);
    voice.stop();
    run.render(37);
    run.audio.reap_pcm();
    mixer.reap_pcm();
    run.render(11);
    let status = [voice.status(), bus.status()];
    assert_eq!(status[0].frames, 174);
    assert_eq!(status[1].frames, 80);
    assert!(status[0].finished && !status[0].limit_reached);
    assert!(status[1].finished && status[1].limit_reached);
    assert!(status.iter().all(|status| status.discontinuities > 0));
    let expected = [voice.finish(), bus.finish()];
    capture.stop();
    let log = capture.snapshot();
    for chunk in [1, 41, 2048] {
        let (mut replay, ids) = replay_finished(log.clone(), &run.samples, chunk);
        for index in 0..2 {
            assert_eq!(replay.recording_status(ids[index]), Some(status[index]));
            let recorded = replay.take_recording(ids[index]).unwrap();
            assert_eq!(recorded.status, expected[index].status);
            assert_eq!(samples(&recorded.clip), samples(&expected[index].clip));
            assert_eq!(recorded.clip.speaker_layout().unwrap(), layout);
            assert_eq!(recorded.clip.frames, expected[index].clip.frames);
            assert_eq!(recorded.clip.sample_rate, 48000);
            assert!(replay.take_recording(ids[index]).is_err());
            assert!(replay.recording_status(ids[index]).is_none());
        }
        assert!(replay.take_recording(u64::MAX).is_err());
    }
}

#[test]
fn command_capture_recording_finish_race_replays_all_admitted_frames_and_native_prefix() {
    for _ in 0..8 {
        let mut run = Run::new();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        let recording = start(&mut run, 4096);
        let consumer = std::thread::spawn(move || {
            while recording.status().frames == 0 {
                std::thread::yield_now();
            }
            recording.finish()
        });
        run.render(8192);
        let native = consumer.join().unwrap();
        run.render(17);
        capture.stop();
        let log = capture.snapshot();
        let admitted = log
            .analyzer_observations
            .iter()
            .filter_map(|observation| match observation.event {
                RecordedAnalyzerEvent::ClipWrite(write) => Some(write.accepted as u64),
                _ => None,
            })
            .sum::<u64>();
        let (mut replay, ids) = replay_finished(log, &run.samples, 113);
        let actual = replay.take_recording(ids[0]).unwrap();
        assert_eq!(actual.clip.frames, admitted);
        assert_eq!(actual.status.max_frames, 4096);
        assert!(actual.clip.frames >= native.clip.frames);
        assert_eq!(
            &samples(&actual.clip)[..samples(&native.clip).len()],
            samples(&native.clip)
        );
    }
}

#[test]
fn command_capture_validates_recording_recipes_and_write_observations() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let recording = start(&mut run, 97);
    run.render(101);
    assert!(recording.status().limit_reached);
    capture.stop();
    let log = capture.snapshot();
    let write = log
        .analyzer_observations
        .iter()
        .position(|observation| matches!(observation.event, RecordedAnalyzerEvent::ClipWrite(_)))
        .unwrap();
    for fault in 0..5 {
        let mut malformed = log.clone();
        if fault < 2 {
            let RecordedAudioCommand::Analyzer { command } = &mut malformed.commands[1].command
            else {
                panic!()
            };
            let RecordedAnalyzerDefinition::Recording {
                options, layout, ..
            } = &mut command.analyzer.as_mut().unwrap().definition
            else {
                panic!()
            };
            if fault == 0 {
                options.max_frames = 0;
            } else {
                *layout = SpeakerLayout::mono();
            }
        } else {
            let RecordedAnalyzerEvent::ClipWrite(write) =
                &mut malformed.analyzer_observations[write].event
            else {
                panic!()
            };
            match fault {
                2 => write.accepted = write.frames + 1,
                3 => write.paused = true,
                4 => write.frames = usize::MAX,
                _ => unreachable!(),
            }
        }
        assert!(
            AudioCommandReplay::new(malformed, &acacia_audio_core::AudioMemory::default()).is_err(),
            "fault {fault}"
        );
    }
    for fault in 0..4 {
        let mut malformed = log.clone();
        match fault {
            0 => {
                malformed.analyzer_observations.remove(write);
            }
            1 => {
                malformed
                    .analyzer_observations
                    .push(malformed.analyzer_observations[write]);
            }
            2 | 3 => {
                let RecordedAnalyzerEvent::ClipWrite(write) =
                    &mut malformed.analyzer_observations[write].event
                else {
                    panic!()
                };
                if fault == 2 {
                    write.frames += 1;
                } else {
                    write.limit_reached = true;
                }
            }
            _ => unreachable!(),
        }
        let mut replay =
            AudioCommandReplay::new(malformed, &acacia_audio_core::AudioMemory::default()).unwrap();
        assert!(replay.render(&mut [0.0; 256]).is_err(), "fault {fault}");
        assert!(replay.render(&mut [0.0; 2]).is_err());
        assert!(replay.take_recording(1).is_err());
    }
}

#[test]
fn command_capture_recording_storage_exhaustion_preserves_live_take_and_limit() {
    let mut run = Run::new();
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_input_bytes: 256,
            ..Default::default()
        })
        .unwrap();
    let recording = start(&mut run, 97);
    run.render(256);
    let recorded = recording.finish();
    assert_eq!(recorded.clip.frames, 97);
    assert!(recorded.status.limit_reached);
    assert_eq!(samples(&recorded.clip), &run.samples[..194]);
    capture.stop();
    let log = capture.snapshot();
    assert!(log.status.missed_input_observations > 0);
    assert!(AudioCommandReplay::new(log, &acacia_audio_core::AudioMemory::default()).is_err());
}

#[test]
fn command_capture_replays_empty_and_paused_recordings_without_filling_unused_budget() {
    for stopped in [false, true] {
        let mut run = Run::new();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        let recording = start(&mut run, 8192);
        if stopped {
            recording.stop();
        } else {
            recording.set_paused(true).unwrap();
        }
        run.render(129);
        let status = recording.status();
        capture.stop();
        let log = capture.snapshot();
        let (mut replay, ids) = replay_finished(log, &run.samples, 5);
        assert_eq!(replay.recording_status(ids[0]), Some(status));
        let actual = replay.take_recording(ids[0]).unwrap();
        let native = recording.finish();
        assert_eq!(actual.status, native.status);
        assert_eq!(actual.status.frames, 0);
        assert_eq!(actual.status.max_frames, 8192);
        assert!(samples(&actual.clip).is_empty());
    }
}

#[test]
fn command_capture_checkpoint_preserves_recording_progress_and_exports_only_interval_pcm() {
    for mode in 0..4 {
        let mut run = Run::new();
        let recording = start(&mut run, if mode == 3 { 29 } else { 137 });
        run.render(37);
        if mode == 1 {
            recording.set_paused(true).unwrap();
        }
        if mode == 2 {
            recording.stop();
        }
        let before = recording.status();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(17);
        if mode == 1 {
            recording.set_paused(false).unwrap();
        }
        run.mixer
            .clock
            .set_replay_sample(run.mixer.clock.current_samples() + 53);
        run.render(211);
        let after = recording.status();
        let native = recording.finish();
        run.render(7);
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
        let id = log
            .checkpoint
            .as_ref()
            .unwrap()
            .analyzers()
            .next()
            .unwrap()
            .id;
        let initial =
            AudioCommandReplay::new(log.clone(), &acacia_audio_core::AudioMemory::default())
                .unwrap();
        assert_eq!(
            initial.recording_status(id),
            Some(AudioRecordingStatus {
                frames: 0,
                ..before
            })
        );
        for chunk in [1, 257] {
            let (mut replay, ids) = replay_finished(log.clone(), &run.samples, chunk);
            let expected = AudioRecordingStatus {
                frames: after.frames - before.frames,
                paused: false,
                finished: true,
                ..after
            };
            assert_eq!(replay.recording_status(ids[0]), Some(expected));
            let actual = replay.take_recording(ids[0]).unwrap();
            assert_eq!(actual.status, expected);
            assert_eq!(
                samples(&actual.clip),
                &samples(&native.clip)[before.frames as usize * 2..]
            );
        }
    }
}

#[test]
fn command_capture_checkpoint_restores_recording_discontinuities_and_pending_resets() {
    use acacia_audio_mixer::mixer::analysis::AudioAnalyzer;
    let mut run = Run::new();
    let (mut tap, recording) = acacia_audio_mixer::pcm::recording::start(
        AudioPcmFormat {
            channels: 2,
            sample_rate: 48000,
        },
        AudioRecordingOptions { max_frames: 1000 },
        None,
        None,
    )
    .unwrap();
    tap.write_stamped(
        &[0.3; 14],
        AudioPcmRead {
            source_frame: 71,
            dropped_frames: 13,
            discontinuous: true,
            ..Default::default()
        },
    );
    tap.reset();
    run.audio
        .try_send(AudioCommand::SetBusAnalyzer {
            bus: BusId(0),
            slot: 3,
            analyzer: Some(Box::new(tap)),
        })
        .unwrap();
    run.render(0);
    for _ in 0..3 {
        let before = recording.status();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(31);
        run.render(71);
        let after = recording.status();
        capture.stop();
        let log = capture.snapshot();
        drop(capture);
        assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
        let (mut replay, ids) = replay_finished(log, &run.samples, 17);
        assert_eq!(
            replay.recording_status(ids[0]),
            Some(AudioRecordingStatus {
                frames: 102,
                ..after
            })
        );
        assert!(after.discontinuities >= before.discontinuities);
        assert_eq!(after.dropped_frames, 13);
        assert_eq!(replay.take_recording(ids[0]).unwrap().clip.frames, 102);
    }
}

#[test]
fn command_capture_checkpoint_enforces_the_recordings_remaining_frame_budget() {
    let mut run = Run::new();
    let _recording = start(&mut run, 137);
    run.render(37);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.render(173);
    capture.stop();
    let mut log = capture.snapshot();
    let write = log
        .analyzer_observations
        .iter_mut()
        .find_map(|o| match &mut o.event {
            RecordedAnalyzerEvent::ClipWrite(write) if write.limit_reached => Some(write),
            _ => None,
        })
        .unwrap();
    assert!(write.accepted < write.frames);
    write.accepted += 1;
    let mut replay =
        AudioCommandReplay::new(log, &acacia_audio_core::AudioMemory::default()).unwrap();
    assert!(replay.render(&mut [0.0; 512]).is_err());
}
