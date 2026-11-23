use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::clip::Waveform;
use acacia_audio_device::command_capture::AudioCommandCaptureLog;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_device::command_capture::RecordedAudioCommand;
use acacia_audio_device::command_capture::RecordedGraphReplacementState;
use acacia_audio_device::command_capture::RecordedSource;
use acacia_audio_device::source_graph::SourceGraphNodeKind;
use acacia_audio_mixer::command_capture::AudioCheckpointStatus;
use acacia_audio_mixer::command_capture::AudioCommandCaptureOptions;
use acacia_audio_mixer::source_graph::GraphReplacementState;
use acacia_audio_mixer::source_graph::GraphValue;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_audio_mixer::voice::oscillator::OscillatorOptions;

use super::*;
use acacia_audio_mixer::source_graph::runtime::replacement::GraphReplacementInternal;
use acacia_audio_mixer::source_graph::runtime::replacement::GraphVoiceInternal;
use acacia_audio_mixer::source_graph::runtime::replacement::{GraphReplacement, GraphVoice};
use std::sync::Arc;

fn replacement(log: &mut AudioCommandCaptureLog) -> &mut RecordedGraphReplacementState {
    let voice = log
        .checkpoint
        .as_mut()
        .unwrap()
        .active
        .iter_mut()
        .flatten()
        .next()
        .unwrap();
    let RecordedSource::Graph {
        replacement: Some(replacement),
        ..
    } = &mut voice.voice.playback.source
    else {
        panic!("graph replacement")
    };
    replacement
}

#[test]
fn command_capture_checkpoint_preserves_pending_crossfading_and_draining_graph_replacements() {
    let clip = Arc::new(clip());
    let old = checkpoint_graphs::source(
        SourceGraphNodeKind::Clip {
            clip: "tone".into(),
            channels: 1,
            looping: true,
            autoplay: true,
        },
        1,
        &clip,
    );
    let new = checkpoint_graphs::source(
        SourceGraphNodeKind::Oscillator {
            options: OscillatorOptions {
                waveform: Waveform::Noise,
                noise_seed: 719,
                ..Default::default()
            },
        },
        1,
        &clip,
    );
    for shape in [
        FadeShape::Linear,
        FadeShape::EaseIn,
        FadeShape::EaseOut,
        FadeShape::SCurve,
    ] {
        for (before, elapsed) in [(79, 0), (113, 13), (197, 61)] {
            for paused in [false, true] {
                let mut run = Run::new();
                let voice = run
                    .audio
                    .play(
                        &old,
                        &PlayOptions {
                            playback_rate: 0.713,
                            ..Default::default()
                        },
                    )
                    .unwrap();
                run.audio
                    .set_graph_value(voice, "gain", GraphValue::Float(0.4), 141)
                    .unwrap();
                run.render(37);
                run.audio
                    .replace_graph(
                        voice,
                        &new,
                        100,
                        Fade {
                            seconds: 61.5 / 48000.0,
                            shape,
                        },
                    )
                    .unwrap();
                run.audio
                    .set_graph_value(voice, "gain", GraphValue::Float(0.7), 211)
                    .unwrap();
                run.render(before - 37);
                if paused {
                    run.audio.pause(voice).unwrap();
                    run.render(13);
                }
                let capture = run.audio.capture_commands(Default::default()).unwrap();
                run.samples.clear();
                run.render(7);
                run.audio
                    .set_graph_value(voice, "gain", GraphValue::Float(0.3), 213)
                    .unwrap();
                if paused {
                    run.render(19);
                    run.audio.resume(voice).unwrap();
                }
                run.render(803);
                assert_eq!(
                    run.audio.graph_replacement_state(voice).unwrap(),
                    GraphReplacementState::Complete
                );
                // A later replacement must still be accepted after the saved tail retires.
                run.audio.replace_graph(voice, &old, 0, Fade::NONE).unwrap();
                run.render(613);
                run.audio.key_off(voice).unwrap();
                run.render(517);
                assert!(run.samples.iter().any(|sample| sample.abs() > 0.01));
                let mut log = checkpoint::finish(run, capture);
                let saved = replacement(&mut log);
                assert_eq!(saved.started, before >= 100);
                assert_eq!(saved.fade.elapsed, elapsed);
                assert!(!saved.complete);
                assert!(
                    saved
                        .graph
                        .history
                        .as_ref()
                        .is_some_and(|history| !history.is_empty())
                );
            }
        }
    }
}

#[test]
fn command_capture_replays_prepared_graph_replacements_including_unreclaimed_completion() {
    for checkpoint in [false, true] {
        for before in [0, 9, 30] {
            let mut run = Run::new();
            let mut old = run
                .audio
                .prepare_graph(&graphs::graph(0.25, "old", 4))
                .unwrap();
            let mut new = run
                .audio
                .prepare_graph(&graphs::graph(0.75, "new", 4))
                .unwrap();
            old.control.take();
            new.control.take();
            let mut graph = GraphVoice::new(old).unwrap();
            graph
                .replace(GraphReplacement::new(new, 5, Fade::linear(7.0 / 48000.0)).unwrap())
                .unwrap();
            for at in 0..before {
                graph.sample(at, 0.731);
            }
            let command = AudioCommand::PlaySourceGraph {
                voice_id: VoiceId(71),
                graph,
                start: VoiceStart::default(),
            };
            let capture = if checkpoint {
                run.audio.try_send(command).unwrap();
                run.audio.capture_commands(Default::default()).unwrap()
            } else {
                let capture = run.audio.capture_commands(Default::default()).unwrap();
                run.audio.try_send(command).unwrap();
                capture
            };
            run.render(37);
            assert!(run.mixer.active_voices.get(&VoiceId(71)).is_some());
            let mut log = checkpoint::finish(run, capture);
            if !checkpoint && before > 5 {
                let mut broken = log.clone();
                let RecordedAudioCommand::Playback { playback } = &mut broken.commands[0].command
                else {
                    panic!()
                };
                let RecordedSource::Graph { graph, .. } = &mut playback.source else {
                    panic!()
                };
                graph.history = None;
                assert!(
                    AudioCommandReplay::new(broken, &acacia_audio_core::AudioMemory::default())
                        .is_err()
                );
            }
            let saved = if checkpoint {
                replacement(&mut log)
            } else {
                let RecordedAudioCommand::Playback { playback } = &mut log.commands[0].command
                else {
                    panic!()
                };
                let RecordedSource::Graph {
                    replacement: Some(replacement),
                    ..
                } = &mut playback.source
                else {
                    panic!()
                };
                replacement
            };
            assert_eq!(saved.started, before > 5);
            assert_eq!(saved.complete, before == 30);
        }
    }
}

#[test]
fn command_capture_checkpoint_preserves_replacements_on_scheduled_and_released_voices() {
    for scheduled in [false, true] {
        let mut run = Run::new();
        let old = graphs::graph(0.5, "gain", 8);
        let new = graphs::graph(0.7, "gain", 8);
        let voice = run
            .audio
            .play(
                &old,
                &PlayOptions {
                    start_at: scheduled.then_some(211.into()),
                    ..Default::default()
                },
            )
            .unwrap();
        run.audio
            .replace_graph(voice, &new, 251, Fade::ease_out(17.0 / 48000.0))
            .unwrap();
        run.audio
            .set_graph_value(voice, "gain", GraphValue::Float(0.3), 253)
            .unwrap();
        if !scheduled {
            run.audio.key_off(voice).unwrap();
        }
        run.render(37);
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(337);
        let log = checkpoint::finish(run, capture);
        let state = log.checkpoint.unwrap();
        assert!(
            state
                .active
                .iter()
                .chain(&state.scheduled)
                .flatten()
                .any(|voice| {
                    matches!(
                        &voice.voice.playback.source,
                        RecordedSource::Graph {
                            replacement: Some(_),
                            ..
                        }
                    )
                })
        );
        assert_eq!(
            state.scheduled.iter().flatten().count(),
            usize::from(scheduled)
        );
    }
}

#[test]
fn command_capture_checkpoint_accounts_for_both_graph_assets_and_retains_them_until_export() {
    let mut run = Run::new();
    let samples: Arc<[f32]> = streams::pcm(96000, 1).into();
    let weak = Arc::downgrade(&samples);
    let clip = Arc::new(AudioClip::buffered(
        Arc::clone(&samples),
        48000,
        1,
        96000,
        2.0,
    ));
    let large = checkpoint_graphs::source(
        SourceGraphNodeKind::Clip {
            clip: "tone".into(),
            channels: 1,
            looping: true,
            autoplay: true,
        },
        1,
        &clip,
    );
    let voice = run
        .audio
        .play(&graphs::graph(0.5, "gain", 8), &PlayOptions::default())
        .unwrap();
    run.audio
        .replace_graph(voice, &large, 100, Fade::linear(3.0 / 48000.0))
        .unwrap();
    run.render(37);
    let rejected = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_checkpoint_bytes: 65536,
            ..Default::default()
        })
        .unwrap();
    run.render(7);
    rejected.stop();
    assert_eq!(
        rejected.snapshot().status.checkpoint,
        AudioCheckpointStatus::CapacityExceeded
    );
    drop(rejected);
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_checkpoint_bytes: 1024 * 1024,
            ..Default::default()
        })
        .unwrap();
    run.samples.clear();
    run.render(713);
    capture.stop();
    let expected = std::mem::take(&mut run.samples);
    drop(run);
    drop(large);
    drop(clip);
    drop(samples);
    assert!(weak.upgrade().is_some());
    let log = capture.snapshot();
    assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
    assert!(log.status.checkpoint_bytes >= 96000 * 4);
    drop(capture);
    assert!(weak.upgrade().is_none());
    assert_eq!(replay(log, &[1, 17, 113]), expected);
}

#[test]
fn command_capture_checkpoint_rejects_inconsistent_graph_replacement_state() {
    for before in [37, 118] {
        let mut run = Run::new();
        let voice = run
            .audio
            .play(&graphs::graph(0.5, "gain", 4), &PlayOptions::default())
            .unwrap();
        run.audio
            .replace_graph(
                voice,
                &graphs::graph(0.75, "gain", 4),
                17,
                Fade::linear(101.0 / 48000.0),
            )
            .unwrap();
        run.render(before);
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(211);
        let log = checkpoint::finish(run, capture);
        for fault in 0..10 {
            let mut broken = log.clone();
            let saved = replacement(&mut broken);
            match fault {
                0 => saved.started = false,
                1 => saved.complete = true,
                2 => saved.fade.current += 0.1,
                3 => saved.fade.duration += 1,
                4 => saved.fade.elapsed = u32::MAX,
                5 => saved.requested_fade.seconds = f32::NAN,
                6 => saved.graph.history = None,
                7 => {
                    saved.graph.history.as_mut().unwrap().pop();
                }
                8 => saved.graph.id = 0,
                _ => saved.fade.shape = FadeShape::EaseIn,
            }
            assert!(
                AudioCommandReplay::new(broken, &acacia_audio_core::AudioMemory::default())
                    .is_err(),
                "fault {fault}"
            );
        }
    }
}
