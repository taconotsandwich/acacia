use acacia_audio_core::channels::Speaker;
use acacia_audio_core::channels::SpeakerLayout;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::clip::AudioCodec;
use acacia_audio_device::command_capture::AudioCommandCaptureLog;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_device::command_capture::RecordedAudioCommand;
use acacia_audio_device::command_capture::RecordedGraph;
use acacia_audio_device::command_capture::RecordedSource;
use acacia_audio_device::source_graph::SourceGraphDefinition;
use acacia_audio_device::source_graph::SourceGraphNodeKind;
use acacia_audio_mixer::command_capture::AudioCommandCaptureOptions;
use acacia_audio_mixer::command_capture::RecordedGraphClipSource;
use acacia_audio_mixer::command_capture::RecordedStreamEvent;
use acacia_audio_mixer::command_capture::RecordedStreamReadStatus;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::source_graph::GraphPin;
use acacia_audio_mixer::source_graph::GraphSignal;
use acacia_audio_mixer::source_graph::GraphValue;
use acacia_audio_mixer::source_graph::SourceGraph;
use acacia_audio_mixer::source_graph::SourceGraphOptions;
use acacia_audio_mixer::state::options::PlayOptions;

use super::*;
use acacia_audio_mixer::source_graph::runtime::replacement::GraphVoiceInternal;
use std::sync::Arc;

fn clip(frames: usize, rate: u32, channels: u16) -> AudioClip {
    let mut bytes = std::io::Cursor::new(Vec::new());
    let mut writer = hound::WavWriter::new(
        &mut bytes,
        hound::WavSpec {
            channels,
            sample_rate: rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for sample in super::streams::pcm(frames, usize::from(channels)) {
        writer.write_sample(sample).unwrap();
    }
    writer.finalize().unwrap();
    AudioClip::streaming_encoded(
        "unavailable-on-replay.wav".into(),
        AudioCodec::Wav,
        bytes.into_inner().into(),
        rate,
        channels,
        frames as u64,
        frames as f64 / f64::from(rate),
    )
}

fn definition(channels: u16, looping: bool) -> SourceGraphDefinition {
    let mut definition = SourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "clip".into(),
                channels,
                looping,
                autoplay: true,
            },
        )
        .node(
            2,
            SourceGraphNodeKind::Input {
                name: "play".into(),
                signal: GraphSignal::Trigger,
                default: None,
            },
        )
        .node(
            3,
            SourceGraphNodeKind::Input {
                name: "rate".into(),
                signal: GraphSignal::Float,
                default: Some(GraphValue::Float(1.0)),
            },
        )
        .connect(GraphPin::new(2, "out"), GraphPin::new(1, "play"))
        .connect(GraphPin::new(3, "out"), GraphPin::new(1, "rate"))
        .output("audio", GraphPin::new(1, "audio"));
    definition
}

fn graph(definition: &SourceGraphDefinition, clip: AudioClip) -> SourceGraph {
    let clip = Arc::new(clip);
    definition
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48000,
            SourceGraphOptions {
                tail_seconds: 0.0,
                ..Default::default()
            },
            |_| Some(Arc::clone(&clip)),
        )
        .unwrap()
}

fn run() -> Run {
    Run::configured(AudioConfig {
        buffer_size: 64,
        physical_voices: 4,
        virtual_voices: 4,
        stream_ring_ms: 20,
        ..Default::default()
    })
}

fn recipe(log: &mut AudioCommandCaptureLog) -> &mut RecordedGraph {
    log.commands
        .iter_mut()
        .find_map(|record| {
            if let RecordedAudioCommand::Playback { playback } = &mut record.command
                && let RecordedSource::Graph { graph, .. } = &mut playback.source
            {
                return Some(graph.as_mut());
            }
            None
        })
        .unwrap()
}

#[test]
fn command_capture_graph_streams_preserve_short_cached_clips_and_empty_eof() {
    for frames in [0, 31, 480] {
        for looping in [false, true] {
            let mut run = run();
            let capture = run.audio.capture_commands(Default::default()).unwrap();
            let source = graph(&definition(1, looping), clip(frames, 24000, 1));
            let voice = run.audio.play(&source, &PlayOptions::default()).unwrap();
            run.render(201);
            run.audio.trigger_graph(voice, "play", 203).unwrap();
            run.render(901);
            capture.stop();
            let mut log = capture.snapshot();
            assert_eq!(log.status.unavailable, 0);
            assert!(log.stream_observations.is_empty());
            let RecordedGraphClipSource::Buffer { samples } = &recipe(&mut log).clip_nodes[0].1
            else {
                panic!("cached stream")
            };
            assert_eq!(samples.len(), frames);
            let expected = std::mem::take(&mut run.samples);
            drop(run);
            drop(source);
            assert_eq!(replay(log, &[1, 73, 999]), expected);
        }
    }
}

#[test]
fn command_capture_graph_streams_replay_live_decoder_reads_restarts_pauses_and_rates() {
    for looping in [false, true] {
        let mut run = run();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        let source = graph(
            &definition(2, looping),
            clip(6000, 24000, 2)
                .with_speaker_layout(
                    SpeakerLayout::new(vec![Speaker::FrontRight, Speaker::FrontLeft]).unwrap(),
                )
                .unwrap(),
        );
        let voice = run
            .audio
            .play(
                &source,
                &PlayOptions {
                    pan: -0.2,
                    ..Default::default()
                },
            )
            .unwrap();
        run.render(991);
        run.audio.trigger_graph(voice, "play", 1001).unwrap();
        run.audio.trigger_graph(voice, "play", 1003).unwrap();
        run.audio
            .set_graph_value(voice, "rate", GraphValue::Float(1.3), 1011)
            .unwrap();
        run.render(81);
        run.audio.pause(voice).unwrap();
        run.render(29);
        run.audio.resume(voice).unwrap();
        run.audio.trigger_graph(voice, "play", 1103).unwrap();
        run.render(1997);
        run.audio.key_off(voice).unwrap();
        run.render(53);
        drop(source);
        let mut log = super::streams::finish(run, capture);
        assert!(matches!(
            recipe(&mut log).clip_nodes[0].1,
            RecordedGraphClipSource::Stream { .. }
        ));
        assert!(
            log.stream_observations
                .iter()
                .any(|observation| matches!(observation.event, RecordedStreamEvent::Pull { .. }))
        );
        assert_eq!(log.status.applied_graph_inputs, 4);
    }
}

#[test]
fn command_capture_graph_stream_nodes_keep_independent_decoders_for_one_asset() {
    let mut definition = definition(1, true);
    definition.outputs.clear();
    definition
        .node(
            4,
            SourceGraphNodeKind::Clip {
                clip: "clip".into(),
                channels: 1,
                looping: false,
                autoplay: false,
            },
        )
        .node(
            5,
            SourceGraphNodeKind::Input {
                name: "second".into(),
                signal: GraphSignal::Trigger,
                default: None,
            },
        )
        .node(
            6,
            SourceGraphNodeKind::Mix {
                channels: 1,
                inputs: 2,
            },
        )
        .connect(GraphPin::new(5, "out"), GraphPin::new(4, "play"))
        .connect(GraphPin::new(1, "audio"), GraphPin::new(6, "in_0"))
        .connect(GraphPin::new(4, "audio"), GraphPin::new(6, "in_1"))
        .output("audio", GraphPin::new(6, "audio"));
    let source = graph(&definition, clip(2000, 48000, 1));
    let mut run = run();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let voice = run.audio.play(&source, &PlayOptions::default()).unwrap();
    run.audio.trigger_graph(voice, "second", 137).unwrap();
    run.audio.trigger_graph(voice, "play", 271).unwrap();
    run.render(1703);
    let mut log = super::streams::finish(run, capture);
    let graph = recipe(&mut log);
    let ids: Vec<_> = graph
        .clip_nodes
        .iter()
        .map(|(_, source)| {
            let RecordedGraphClipSource::Stream { stream } = source else {
                panic!("stream")
            };
            stream.id
        })
        .collect();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
    for id in ids {
        assert!(
            log.stream_observations
                .iter()
                .any(|event| event.stream == id)
        );
    }
}

#[test]
fn command_capture_graph_stream_replacement_replays_crossfade_and_decoder_retirement() {
    let definition = definition(1, true);
    let streamed = graph(&definition, clip(4000, 44100, 1));
    let buffered = graph(
        &definition,
        AudioClip::buffered(vec![0.3; 31].into(), 24000, 1, 31, 31.0 / 24000.0),
    );
    let mut run = run();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let voice = run.audio.play(&buffered, &PlayOptions::default()).unwrap();
    run.render(51);
    run.audio
        .replace_graph(voice, &streamed, 70, Fade::linear(41.0 / 48000.0))
        .unwrap();
    run.audio.trigger_graph(voice, "play", 73).unwrap();
    run.render(731);
    run.audio
        .replace_graph(voice, &streamed, 800, Fade::s_curve(71.0 / 48000.0))
        .unwrap();
    run.audio.trigger_graph(voice, "play", 803).unwrap();
    run.render(941);
    run.audio
        .replace_graph(voice, &buffered, 1740, Fade::linear(31.0 / 48000.0))
        .unwrap();
    run.render(137);
    drop(streamed);
    drop(buffered);
    let log = super::streams::finish(run, capture);
    assert_eq!(
        log.commands
            .iter()
            .filter(|record| matches!(
                record.command,
                RecordedAudioCommand::GraphReplacement { .. }
            ))
            .count(),
        3
    );
}

#[test]
fn command_capture_graph_stream_import_rejects_missing_extra_or_mismatched_nodes() {
    let mut run = run();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let source = graph(&definition(1, true), clip(2000, 48000, 1));
    run.audio.play(&source, &PlayOptions::default()).unwrap();
    run.render(97);
    let log = super::streams::finish(run, capture);
    let mut broken = log.clone();
    recipe(&mut broken).clip_nodes.clear();
    assert!(AudioCommandReplay::new(broken, &acacia_audio_core::AudioMemory::default()).is_err());
    let mut broken = log.clone();
    let graph = recipe(&mut broken);
    graph.clip_nodes.push((99, graph.clip_nodes[0].1.clone()));
    assert!(AudioCommandReplay::new(broken, &acacia_audio_core::AudioMemory::default()).is_err());
    for invalid_claim in [false, true] {
        let mut broken = log.clone();
        let RecordedGraphClipSource::Stream { stream } = &mut recipe(&mut broken).clip_nodes[0].1
        else {
            panic!("stream")
        };
        if invalid_claim {
            stream.claimed_cursor = None;
        } else {
            stream.channels = 2;
        }
        assert!(
            AudioCommandReplay::new(broken, &acacia_audio_core::AudioMemory::default()).is_err()
        );
    }
}

#[test]
fn command_capture_stopping_graph_stream_capture_preserves_its_recorded_prefix() {
    let mut run = run();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let source = graph(&definition(1, true), clip(3000, 48000, 1));
    let voice = run.audio.play(&source, &PlayOptions::default()).unwrap();
    run.render(199);
    capture.stop();
    let before = capture.snapshot();
    let expected = run.samples.clone();
    run.audio.trigger_graph(voice, "play", 210).unwrap();
    run.render(991);
    let after = capture.snapshot();
    assert_eq!(
        serde_json::to_vec(&before.stream_observations).unwrap(),
        serde_json::to_vec(&after.stream_observations).unwrap()
    );
    drop(run);
    assert_eq!(replay(before, &[11]), expected);
    assert_eq!(replay(after, &[19]), expected);
}

#[test]
fn command_capture_graph_stream_queue_failure_detaches_before_retry() {
    let (audio, rx, mixer) = setup(1);
    let mut run = Run {
        audio,
        rx,
        mixer,
        samples: Vec::new(),
    };
    let source = graph(&definition(1, true), clip(9000, 48000, 1));
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    begin(&run.rx, &mut run.mixer);
    let mut renderer = run.audio.prepare_graph(&source).unwrap();
    let _control = renderer.control.take();
    run.audio.set_master_volume(0.7).unwrap();
    let command = AudioCommand::PlaySourceGraph {
        voice_id: VoiceId(91),
        start: VoiceStart::default(),
        graph: acacia_audio_mixer::source_graph::runtime::replacement::GraphVoice::new(renderer)
            .unwrap(),
    };
    let returned = run.audio.try_send(command).unwrap_err();
    capture.stop();
    run.render(1);
    run.audio.try_send(returned).unwrap();
    run.render(101);
    assert!(capture.snapshot().stream_observations.is_empty());
    assert!(run.samples.iter().any(|sample| sample.abs() > 0.01));
}

#[test]
fn command_capture_graph_stream_exhaustion_keeps_playback_and_refuses_incomplete_replay() {
    let mut run = run();
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_input_bytes: 256,
            ..Default::default()
        })
        .unwrap();
    let source = graph(&definition(1, true), clip(2000, 48000, 1));
    run.audio.play(&source, &PlayOptions::default()).unwrap();
    run.render(101);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert!(log.status.missed_input_observations > 0);
    assert!(run.samples.iter().any(|sample| sample.abs() > 0.01));
    assert!(AudioCommandReplay::new(log, &acacia_audio_core::AudioMemory::default()).is_err());
}

#[test]
fn command_capture_graph_stream_restarts_after_the_recorded_decoder_reaches_eof() {
    let mut run = run();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let source = graph(&definition(1, false), clip(481, 24000, 1));
    let voice = run.audio.play(&source, &PlayOptions::default()).unwrap();
    let mut previous_ends = 0;
    for restart in [false, true] {
        if restart {
            run.audio
                .trigger_graph(voice, "play", run.mixer.clock.current_samples())
                .unwrap();
        }

        crate::workloads::wait::wait_until("decoder did not finish", None, || {
            run.render(127);
            let ends = capture
                .snapshot()
                .stream_observations
                .iter()
                .filter(|observation| {
                    matches!(
                        observation.event,
                        RecordedStreamEvent::Pull {
                            status: RecordedStreamReadStatus::Ended,
                            ..
                        }
                    )
                })
                .count();
            if ends > previous_ends {
                // Drain the resampler before triggering another playback.
                run.render(71);
                previous_ends = capture
                    .snapshot()
                    .stream_observations
                    .iter()
                    .filter(|observation| {
                        matches!(
                            observation.event,
                            RecordedStreamEvent::Pull {
                                status: RecordedStreamReadStatus::Ended,
                                ..
                            }
                        )
                    })
                    .count();
                return Some(());
            }

            None
        });
    }
    drop(source);
    let log = super::streams::finish(run, capture);
    assert_eq!(log.status.applied_graph_inputs, 1);
}
