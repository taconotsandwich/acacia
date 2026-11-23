use super::*;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_device::command_capture::AudioCommandCaptureLog;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_device::command_capture::RecordedAudioCommand;
#[cfg(feature = "analysis")]
use acacia_audio_mixer::analysis::OnsetOptions;
use acacia_audio_mixer::analysis::{OnsetAnalyzer, OnsetShared};
use acacia_audio_mixer::command_capture::AudioCheckpointStatus;
use acacia_audio_mixer::command_capture::AudioCommandCaptureOptions;
use acacia_audio_mixer::command_capture::RecordedAnalyzerBlock;
use acacia_audio_mixer::command_capture::RecordedAnalyzerDefinition;
use acacia_audio_mixer::command_capture::RecordedAnalyzerEvent;
use acacia_audio_mixer::state::options::PlayOptions;
use std::sync::Arc;

fn bursts() -> AudioClip {
    let mut pcm = vec![0.0; 96000];
    for start in [9600, 28800, 48000, 67200] {
        for (index, sample) in pcm[start..start + 1920].iter_mut().enumerate() {
            *sample = 0.5 * (std::f32::consts::TAU * 1000.0 * index as f32 / 48000.0).sin();
        }
    }
    AudioClip::buffered(pcm.into(), 48000, 1, 96000, 2.0)
}

fn attach(run: &Run, capacity: usize) -> Arc<OnsetShared> {
    let analyzer = OnsetAnalyzer::new(
        &OnsetOptions {
            event_capacity: capacity,
            ..Default::default()
        },
        48000,
        None,
    )
    .unwrap();
    let shared = analyzer.shared();
    run.audio
        .try_send(AudioCommand::SetBusAnalyzer {
            bus: BusId(0),
            slot: 0,
            analyzer: Some(Box::new(analyzer)),
        })
        .unwrap();
    shared
}

fn replay_finished(log: AudioCommandCaptureLog, expected: &[f32]) -> (AudioCommandReplay, u64) {
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(log.status.missed_commands, 0);
    assert_eq!(log.status.missed_input_observations, 0);
    let id = log.analyzer_observations[0].analyzer;
    let serialized = serde_json::to_vec(&log).unwrap();
    let mut replay = AudioCommandReplay::new(
        serde_json::from_slice(&serialized).unwrap(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut actual = Vec::new();
    while !replay.is_finished() {
        let mut output = [0.0; 674];
        let frames = replay.render(&mut output).unwrap();
        actual.extend_from_slice(&output[..frames * 2]);
    }
    assert_eq!(actual, expected);
    (replay, id)
}

fn decisions(log: &AudioCommandCaptureLog) -> Vec<bool> {
    log.analyzer_observations
        .iter()
        .filter_map(|observation| match observation.event {
            RecordedAnalyzerEvent::Onset { accepted, .. } => Some(accepted),
            _ => None,
        })
        .collect()
}

#[test]
fn command_capture_replays_onset_queue_admission_independently_of_replay_polling() {
    for poll_frequently in [false, true] {
        let mut run = Run::new();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        let shared = attach(&run, 1);
        run.audio.play(&bursts(), &PlayOptions::default()).unwrap();
        let mut expected_events = Vec::new();
        for chunk in 0..24 {
            run.render(4000);
            if poll_frequently || chunk == 8 {
                expected_events.extend(std::iter::from_fn(|| shared.poll()));
            }
        }
        expected_events.extend(std::iter::from_fn(|| shared.poll()));
        let snapshot = shared.read().unwrap();
        assert_eq!(snapshot.onset_count, 4);
        assert_eq!(snapshot.dropped_events, if poll_frequently { 0 } else { 2 });
        assert_eq!(expected_events.len(), if poll_frequently { 4 } else { 2 });
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(
            decisions(&log),
            if poll_frequently {
                vec![true; 4]
            } else {
                vec![true, false, true, false]
            }
        );
        let (replay, id) = replay_finished(log, &run.samples);
        assert_eq!(replay.onset(id), Some(snapshot));
        let actual: Vec<_> = std::iter::from_fn(|| replay.poll_onset(id)).collect();
        assert_eq!(actual, expected_events);
        assert_eq!(replay.onset(id), Some(snapshot));
        assert!(replay.poll_onset(u64::MAX).is_none());
    }
}

#[test]
fn command_capture_replays_onset_resets_and_clears_queued_events() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let shared = attach(&run, 2);
    run.audio.play(&bursts(), &PlayOptions::default()).unwrap();
    run.render(20000);
    assert_eq!(shared.read().unwrap().onset_count, 1);
    run.audio
        .try_send(AudioCommand::SetDspClockPause { paused: true })
        .unwrap();
    shared.request_reset();
    run.render(401);
    run.audio
        .try_send(AudioCommand::SetDspClockPause { paused: false })
        .unwrap();
    run.render(4000);
    assert_eq!(shared.read().unwrap().onset_count, 0);
    assert!(shared.poll().is_none());
    run.render(40000);
    run.render(32000);
    let expected: Vec<_> = std::iter::from_fn(|| shared.poll()).collect();
    let snapshot = shared.read().unwrap();
    assert_eq!(snapshot.onset_count, 3);
    assert_eq!(snapshot.dropped_events, 1);
    capture.stop();
    let log = capture.snapshot();
    assert!(log.analyzer_observations.iter().any(|observation| matches!(
        observation.event,
        RecordedAnalyzerEvent::Block(RecordedAnalyzerBlock { reset: true, .. })
    )));
    let (replay, id) = replay_finished(log, &run.samples);
    assert_eq!(replay.onset(id), Some(snapshot));
    assert_eq!(
        std::iter::from_fn(|| replay.poll_onset(id)).collect::<Vec<_>>(),
        expected
    );
}

#[test]
fn command_capture_validates_onset_recipes_and_runtime_decisions() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    attach(&run, 2);
    run.audio.play(&bursts(), &PlayOptions::default()).unwrap();
    run.render(48000);
    run.render(48000);
    capture.stop();
    let log = capture.snapshot();
    let first = log
        .analyzer_observations
        .iter()
        .position(|observation| matches!(observation.event, RecordedAnalyzerEvent::Onset { .. }))
        .unwrap();
    for fault in 0..3 {
        let mut malformed = log.clone();
        if fault == 0 {
            let RecordedAudioCommand::Analyzer { command } = &mut malformed.commands[0].command
            else {
                panic!()
            };
            let RecordedAnalyzerDefinition::Onset { options, .. } =
                &mut command.analyzer.as_mut().unwrap().definition
            else {
                panic!()
            };
            options.event_capacity = 0;
        } else {
            let RecordedAnalyzerEvent::Onset {
                strength_bits,
                sample_rate,
                ..
            } = &mut malformed.analyzer_observations[first].event
            else {
                panic!()
            };
            if fault == 1 {
                *strength_bits = f32::NAN.to_bits();
            } else {
                *sample_rate = 0;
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
                malformed.analyzer_observations.remove(first);
            }
            1 => {
                malformed
                    .analyzer_observations
                    .push(malformed.analyzer_observations[first]);
            }
            2 => {
                let RecordedAnalyzerEvent::Onset { dsp_sample, .. } =
                    &mut malformed.analyzer_observations[first].event
                else {
                    panic!()
                };
                *dsp_sample += 1;
            }
            3 => {
                let RecordedAnalyzerEvent::Onset { strength_bits, .. } =
                    &mut malformed.analyzer_observations[first].event
                else {
                    panic!()
                };
                *strength_bits = 7.0_f32.to_bits();
            }
            _ => unreachable!(),
        }
        let mut replay =
            AudioCommandReplay::new(malformed, &acacia_audio_core::AudioMemory::default()).unwrap();
        assert!(
            replay
                .render(&mut vec![0.0; run.samples.len() + 2])
                .is_err(),
            "fault {fault}"
        );
        assert!(replay.render(&mut [0.0; 2]).is_err());
    }
}

#[test]
fn command_capture_onset_observation_exhaustion_preserves_live_queue_pressure() {
    let mut run = Run::new();
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_input_bytes: 256,
            ..Default::default()
        })
        .unwrap();
    let shared = attach(&run, 1);
    run.audio.play(&bursts(), &PlayOptions::default()).unwrap();
    run.render(48000);
    run.render(48000);
    let snapshot = shared.read().unwrap();
    assert_eq!(snapshot.onset_count, 4);
    assert_eq!(snapshot.dropped_events, 3);
    assert_eq!(std::iter::from_fn(|| shared.poll()).count(), 1);
    capture.stop();
    let log = capture.snapshot();
    assert!(log.status.missed_input_observations > 0);
    assert!(log.status.input_bytes <= 256);
    assert!(AudioCommandReplay::new(log, &acacia_audio_core::AudioMemory::default()).is_err());
}

#[test]
fn command_capture_checkpoint_preserves_onset_history_and_prior_queue_pressure() {
    for warm in [0, 9871, 12017, 31031] {
        let mut run = Run::new();
        let shared = attach(&run, 1);
        run.audio.play(&bursts(), &PlayOptions::default()).unwrap();
        run.render(warm);
        let before = shared.read();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(35000 - warm);
        // An event already queued before capture must not be replayed, but it
        // still determines whether the original accepted later detections.
        let queued = shared.poll();
        let was_full = warm >= 12017;
        if was_full {
            assert!(queued.is_some());
        }
        let mut expected: Vec<_> = queued.filter(|_| !was_full).into_iter().collect();
        run.render(35000);
        expected.extend(std::iter::from_fn(|| shared.poll()));
        run.render(26000);
        expected.extend(std::iter::from_fn(|| shared.poll()));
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
        assert_eq!(initial.onset(id), before);
        assert!(initial.poll_onset(id).is_none());
        let (replay, replay_id) = replay_finished(log.clone(), &run.samples);
        assert_eq!(replay_id, id);
        assert_eq!(replay.onset(id), shared.read());
        assert_eq!(
            std::iter::from_fn(|| replay.poll_onset(id)).collect::<Vec<_>>(),
            expected
        );
        assert_eq!(shared.read().unwrap().onset_count, 4);
        assert_eq!(shared.read().unwrap().dropped_events, 2);
        for fault in 0..4 {
            let mut broken = log.clone();
            {
                let mut entries = broken.checkpoint.as_mut().unwrap().analyzers_mut();
                let analyzer = entries.next().unwrap();
                match fault {
                    0 => analyzer.history = None,
                    1 => analyzer.history.as_mut().unwrap().clear(),
                    2 => {
                        analyzer.history.as_mut().unwrap().pop();
                    }
                    _ => analyzer.history.as_mut().unwrap().push(0),
                }
            }
            assert!(
                AudioCommandReplay::new(broken, &acacia_audio_core::AudioMemory::default())
                    .is_err()
            );
        }
    }
}

#[test]
fn command_capture_checkpoint_keeps_onset_resets_and_repeated_capture_ownership() {
    let mut run = Run::new();
    let shared = attach(&run, 1);
    run.audio
        .play(
            &bursts(),
            &PlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    run.render(12017);
    for reset in [false, true, false] {
        run.audio.set_paused(true).unwrap();
        run.render(173);
        if reset {
            shared.request_reset();
        }
        let before = shared.read();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(137);
        run.audio.set_paused(false).unwrap();
        run.render(31987);
        run.render(24071);
        capture.stop();
        let log = capture.snapshot();
        drop(capture);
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
        assert_eq!(initial.onset(id), before);
        let (replay, _) = replay_finished(log, &run.samples);
        assert_eq!(replay.onset(id), shared.read());
    }
}
