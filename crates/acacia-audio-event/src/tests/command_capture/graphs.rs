use super::*;
use acacia_audio_mixer::command::VoiceGroupStorageInternal;
use acacia_audio_mixer::source_graph::runtime::replacement::GraphVoiceInternal;
use std::sync::Arc;

pub(super) fn graph(value: f32, name: &str, capacity: u32) -> SourceGraph {
    let mut definition = SourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "tone".into(),
                channels: 1,
                looping: true,
                autoplay: true,
            },
        )
        .node(
            2,
            SourceGraphNodeKind::Input {
                name: name.into(),
                signal: GraphSignal::Float,
                default: Some(GraphValue::Float(1.0)),
            },
        )
        .node(
            3,
            SourceGraphNodeKind::Gain {
                channels: 1,
                gain: 1.0,
            },
        )
        .node(
            4,
            SourceGraphNodeKind::Input {
                name: "play".into(),
                signal: GraphSignal::Trigger,
                default: None,
            },
        )
        .connect(GraphPin::new(1, "audio"), GraphPin::new(3, "audio"))
        .connect(GraphPin::new(2, "out"), GraphPin::new(3, "gain"))
        .connect(GraphPin::new(4, "out"), GraphPin::new(1, "play"))
        .output("audio", GraphPin::new(3, "audio"));
    definition
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48000,
            SourceGraphOptions {
                tail_seconds: 4.0 / 48000.0,
                control_capacity: capacity,
            },
            |_| {
                Some(Arc::new(AudioClip::buffered(
                    vec![value; 64].into(),
                    48000,
                    1,
                    64,
                    64.0 / 48000.0,
                )))
            },
        )
        .unwrap()
}

#[test]
fn command_capture_replay_preserves_graph_input_order_late_controls_and_voice_pauses() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let source = graph(0.25, "gain", 8);
    let voice = run
        .audio
        .play(
            &source,
            &PlayOptions {
                start_at: Some(3.into()),
                ..Default::default()
            },
        )
        .unwrap();
    run.audio
        .set_graph_value(voice, "gain", GraphValue::Float(0.25), 19)
        .unwrap();
    run.audio.trigger_graph(voice, "play", 5).unwrap();
    run.audio
        .set_graph_value(voice, "gain", GraphValue::Float(0.5), 7)
        .unwrap();
    run.audio
        .set_graph_value(voice, "gain", GraphValue::Float(0.75), 7)
        .unwrap();
    run.render(13);
    run.audio.pause(voice).unwrap();
    run.audio
        .set_graph_value(voice, "gain", GraphValue::Float(1.0), 14)
        .unwrap();
    run.render(11);
    run.audio.resume(voice).unwrap();
    run.render(20);
    run.audio
        .set_graph_value(voice, "gain", GraphValue::Float(0.1), 1)
        .unwrap();
    run.render(65);
    run.audio.key_off(voice).unwrap();
    run.render(17);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(log.status.applied_graph_inputs, 6);
    assert_eq!(log.graph_inputs[0].application.unwrap().dsp_sample, 24);
    assert_eq!(log.graph_inputs[4].application.unwrap().dsp_sample, 24);
    assert_eq!(log.graph_inputs[4].application.unwrap().sample_index, 10);
    assert_eq!(log.graph_inputs[5].application.unwrap().dsp_sample, 44);
    let expected = std::mem::take(&mut run.samples);
    drop(run);
    drop(source);
    assert_eq!(replay(log, &[1, 29, 73]), expected);
}

#[test]
fn command_capture_replay_rebuilds_graph_replacement_assets_and_crossfade_tails() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let old = graph(0.25, "old", 8);
    let new = graph(0.75, "new", 8);
    let voice = run.audio.play(&old, &PlayOptions::default()).unwrap();
    run.audio
        .set_graph_value(voice, "old", GraphValue::Float(0.5), 3)
        .unwrap();
    run.audio
        .set_graph_value(voice, "old", GraphValue::Float(0.0), 9999)
        .unwrap();
    run.render(7);
    run.audio
        .replace_graph(voice, &new, 11, Fade::linear(4.0 / 48000.0))
        .unwrap();
    run.audio
        .set_graph_value(voice, "new", GraphValue::Float(0.4), 14)
        .unwrap();
    run.render(35);
    run.audio
        .replace_graph(voice, &old, 43, Fade::NONE)
        .unwrap();
    run.audio
        .set_graph_value(voice, "old", GraphValue::Float(0.7), 44)
        .unwrap();
    run.render(131);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(log.status.applied_graph_inputs, 3);
    assert_eq!(log.status.discarded_graph_inputs, 1);
    assert_ne!(log.graph_inputs[0].graph_id, log.graph_inputs[2].graph_id);
    assert_ne!(log.graph_inputs[0].graph_id, log.graph_inputs[3].graph_id);
    let expected = std::mem::take(&mut run.samples);
    drop(run);
    drop(old);
    drop(new);
    assert_eq!(replay(log, &[5, 17, 61]), expected);
}

#[test]
fn command_capture_graph_inputs_share_capture_budget_and_exclude_refused_writes() {
    let mut run = Run::new();
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_commands: 3,
            ..Default::default()
        })
        .unwrap();
    let voice = run
        .audio
        .play(&graph(0.5, "gain", 2), &PlayOptions::default())
        .unwrap();
    run.audio.trigger_graph(voice, "play", 5).unwrap();
    run.audio
        .set_graph_value(voice, "gain", GraphValue::Float(0.5), 6)
        .unwrap();
    assert!(matches!(
        run.audio.trigger_graph(voice, "play", 7),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(capture.snapshot().status.accepted_graph_inputs, 2);
    run.render(8);
    run.audio.trigger_graph(voice, "play", 9).unwrap();
    run.audio.set_master_volume(0.5).unwrap();
    run.render(8);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.accepted_graph_inputs, 3);
    assert_eq!(log.status.missed_graph_inputs, 1);
    assert_eq!(log.status.missed_commands, 1);
    assert_eq!(log.graph_inputs.len(), 2);
    assert!(AudioCommandReplay::new(log, &acacia_audio_core::AudioMemory::default()).is_err());
}

#[test]
fn command_capture_graph_receipts_measure_mid_callback_admission_and_retire_off_thread() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    begin(&run.rx, &mut run.mixer);
    let source = graph(0.5, "gain", 2);
    let mut renderer = run.audio.prepare_graph(&source).unwrap();
    let mut control = renderer.control.take().unwrap();
    run.audio
        .try_send(AudioCommand::PlaySourceGraph {
            voice_id: VoiceId(99),
            start: VoiceStart::default(),
            graph: acacia_audio_mixer::source_graph::runtime::replacement::GraphVoice::new(
                renderer,
            )
            .unwrap(),
        })
        .unwrap();
    let AudioCommand::Captured(mut captured) = run.rx.recv().unwrap() else {
        panic!("capture")
    };
    let AudioCommand::PlaySourceGraph { mut graph, .. } = captured.command.take().unwrap() else {
        panic!("graph")
    };
    let mut expected = Vec::new();
    for tick in 0..64 {
        if tick == 17 {
            control
                .send("gain", Some(GraphValue::Float(0.5)), 0)
                .unwrap();
        }
        if tick == 31 {
            control
                .send("gain", Some(GraphValue::Float(0.25)), 19)
                .unwrap();
        }
        let mut sample = 0.0;
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            sample = graph.sample(tick, 1.0).0[0]
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
        expected.push(sample);
    }
    control
        .send("gain", Some(GraphValue::Float(0.0)), 64)
        .unwrap();
    control
        .send("gain", Some(GraphValue::Float(1.0)), 65)
        .unwrap();
    capture.stop();
    let mut log = capture.snapshot();
    assert_eq!(log.graph_inputs[0].submitted_dsp_sample, 0);
    assert_eq!(log.graph_inputs[0].application.unwrap().sample_index, 17);
    assert_eq!(log.graph_inputs[1].application.unwrap().sample_index, 31);
    // This test drives the graph between admissions without a mixer callback.
    // The graph registry needs the already captured construction recipe.
    log.commands[0].disposition = AudioCommandDisposition::Dispatched;
    let mut log = log.rehost::<RuntimeHost>();
    let replay_memory = acacia_audio_core::AudioMemory::default();
    let mut registry = acacia_audio_mixer::command_capture::graph_replay::GraphReplayRegistry::new(
        &log,
        &replay_memory,
    )
    .unwrap();
    let mut streams = crate::command_capture::stream::StreamReplayRegistry::new(
        &log.commands,
        Vec::new(),
        None,
        &replay_memory,
    )
    .unwrap();
    let acacia_audio_mixer::RecordedAudioCommand::Playback { playback } =
        log.commands.remove(0).command
    else {
        panic!("playback")
    };
    let acacia_audio_mixer::RecordedSource::Graph { graph: recipe, .. } = playback.source else {
        panic!("recipe")
    };
    let registry_storage = replay_memory.usage(None).reserved_bytes;
    replay_memory.set_limit(None, registry_storage).unwrap();
    assert!(matches!(
        recipe.clone().prepare(48000, &mut registry, &mut streams),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(replay_memory.usage(None).reserved_bytes, registry_storage);
    replay_memory.set_limit(None, u64::MAX).unwrap();
    let mut replayed = recipe.prepare(48000, &mut registry, &mut streams).unwrap();
    let prepared = Arc::clone(&replayed.program);
    let actual: Vec<_> = (0..64)
        .map(|tick| replayed.sample(tick, 1.0).0[0])
        .collect();
    assert_eq!(actual, expected);
    assert_eq!(&actual[..17], &[0.5; 17]);
    assert_eq!(&actual[17..31], &[0.25; 14]);
    assert_eq!(&actual[31..], &[0.125; 33]);
    drop(replayed);
    assert!(
        replay_memory
            .usage(Some(acacia_audio_core::AudioMemoryCategory::Dsp))
            .reserved_bytes
            > 0
    );
    drop(prepared);
    assert!(replay_memory.usage(None).reserved_bytes > 0);
    drop(registry);
    drop(streams);
    assert_eq!(
        replay_memory
            .usage(Some(acacia_audio_core::AudioMemoryCategory::Dsp))
            .reserved_bytes,
        0
    );
    drop(log);
    drop(capture);
    drop(captured);
    drop(control);
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        for tick in 64..70 {
            graph.sample(tick, 1.0);
        }
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
}

#[test]
fn command_capture_graph_pending_controls_and_imported_receipts_are_checked() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let voice = run
        .audio
        .play(&graph(0.25, "gain", 8), &PlayOptions::default())
        .unwrap();
    run.audio
        .set_graph_value(voice, "gain", GraphValue::Float(0.5), 3)
        .unwrap();
    run.audio.trigger_graph(voice, "play", 9999).unwrap();
    run.render(16);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.queued_graph_inputs, 1);
    assert_eq!(replay(log.clone(), &[7]), run.samples);
    let captured_samples = run.samples.clone();
    run.audio
        .set_graph_value(voice, "gain", GraphValue::Float(0.7), 17)
        .unwrap();
    run.render(10000);
    let settled = capture.snapshot();
    assert_eq!(settled.status.applied_graph_inputs, 2);
    assert_eq!(settled.render_blocks, log.render_blocks);
    let mut duplicate = settled.clone();
    duplicate.graph_inputs[1]
        .application
        .as_mut()
        .unwrap()
        .order = 0;
    assert!(
        AudioCommandReplay::new(duplicate, &acacia_audio_core::AudioMemory::default()).is_err()
    );
    assert_eq!(replay(settled, &[3]), captured_samples);
    let mut changed = log.clone();
    changed.graph_inputs[0].input = usize::MAX;
    assert!(AudioCommandReplay::new(changed, &acacia_audio_core::AudioMemory::default()).is_err());
    let mut changed = log.clone();
    changed.graph_inputs[0].disposition = GraphInputDisposition::Queued;
    assert!(AudioCommandReplay::new(changed, &acacia_audio_core::AudioMemory::default()).is_err());
    let mut changed = log.clone();
    changed.graph_inputs[0].graph_id = u64::MAX;
    assert!(AudioCommandReplay::new(changed, &acacia_audio_core::AudioMemory::default()).is_err());
    let mut changed = log;
    changed.graph_inputs[0]
        .application
        .as_mut()
        .unwrap()
        .dsp_sample += 1;
    let mut replay =
        AudioCommandReplay::new(changed, &acacia_audio_core::AudioMemory::default()).unwrap();
    assert!(replay.render(&mut [0.0; 32]).is_err());
    assert!(replay.render(&mut [0.0; 32]).is_err());
}

#[test]
fn command_capture_replay_preserves_seeded_graph_generators_dsp_and_ir_channel_metadata() {
    let mut definition = SourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Granular {
                clip: "grain".into(),
                options: GranularOptions {
                    seed: 957,
                    grains_per_second: 500.0,
                    ..Default::default()
                },
                autoplay: true,
            },
        )
        .node(
            2,
            SourceGraphNodeKind::Oscillator {
                options: OscillatorOptions {
                    waveform: Waveform::Noise,
                    noise_seed: 43,
                    ..Default::default()
                },
            },
        )
        .node(
            3,
            SourceGraphNodeKind::Gain {
                channels: 2,
                gain: 1.0,
            },
        )
        .node(
            4,
            SourceGraphNodeKind::Effect {
                effect: DspEffectConfig::Delay {
                    time_ms: 3.7,
                    feedback: 0.2,
                    mix: 0.5,
                }
                .into(),
                channels: 2,
            },
        )
        .connect(GraphPin::new(1, "audio"), GraphPin::new(3, "audio"))
        .connect(GraphPin::new(2, "value"), GraphPin::new(3, "gain"))
        .connect(GraphPin::new(3, "audio"), GraphPin::new(4, "audio"));
    #[cfg(feature = "convolution")]
    definition
        .node(
            5,
            SourceGraphNodeKind::Effect {
                effect: DspEffectConfig::ConvolutionReverb {
                    ir: "ir".into(),
                    mix: 0.7,
                    gain_db: -3.0,
                }
                .into(),
                channels: 2,
            },
        )
        .connect(GraphPin::new(4, "audio"), GraphPin::new(5, "audio"));
    definition.output(
        "audio",
        GraphPin::new(if cfg!(feature = "convolution") { 5 } else { 4 }, "audio"),
    );
    let graph = definition
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48000,
            SourceGraphOptions::default(),
            |name| {
                Some(Arc::new(if name == "ir" {
                    AudioClip::buffered(
                        vec![0.3, 0.8, -0.1, 0.2].into(),
                        48000,
                        2,
                        2,
                        2.0 / 48000.0,
                    )
                    .with_speaker_layout(
                        SpeakerLayout::new(vec![Speaker::FrontRight, Speaker::FrontLeft]).unwrap(),
                    )
                    .unwrap()
                } else {
                    clip()
                }))
            },
        )
        .unwrap();
    let mut recordings = Vec::new();
    for warmup in [0, 733] {
        let mut run = Run::new();
        if warmup != 0 {
            run.audio.play(&graph, &PlayOptions::default()).unwrap();
            run.render(warmup);
            run.samples.clear();
        }
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        if warmup == 0 {
            run.audio.play(&graph, &PlayOptions::default()).unwrap();
        }
        run.render(511);
        run.render(2031);
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
        assert_eq!(log.status.unavailable, 0);
        assert!(run.samples.iter().any(|sample| sample.abs() > 0.0001));
        recordings.push((log, std::mem::take(&mut run.samples)));
    }
    drop(graph);
    for (log, expected) in recordings {
        assert_eq!(replay(log, &[3, 117, 2048]), expected);
    }
}

#[test]
fn command_capture_replay_keeps_grouped_graph_inputs_waiting_for_the_group() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let source = graph(0.5, "gain", 4);
    let mut renderer = run.audio.prepare_graph(&source).unwrap();
    let mut control = renderer.control.take().unwrap();
    control
        .send("gain", Some(GraphValue::Float(0.25)), 2)
        .unwrap();
    let ready = Arc::new(AtomicBool::new(false));
    let gate = Arc::new(
        acacia_audio_mixer::voice::group::GroupStart::new(
            vec![
                acacia_audio_mixer::voice::stream::manual::PrimingSignal::new(
                    Arc::clone(&ready),
                    None,
                ),
            ],
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap(),
    );
    run.audio
        .try_send(AudioCommand::PlayGroup(
            acacia_audio_mixer::command::VoiceGroup {
                _storage: acacia_audio_mixer::command::VoiceGroup::reserve(1, &run.audio.memory())
                    .unwrap(),
                commands: vec![Some(AudioCommand::PlaySourceGraph {
                    voice_id: VoiceId(91),
                    start: VoiceStart::default(),
                    graph: acacia_audio_mixer::source_graph::runtime::replacement::GraphVoice::new(
                        renderer,
                    )
                    .unwrap(),
                })]
                .into_boxed_slice(),
                start: gate,
            },
        ))
        .unwrap();
    run.render(64);
    assert_eq!(capture.snapshot().status.queued_graph_inputs, 1);
    ready.store(true, Ordering::Release);
    run.render(37);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    let at = log.graph_inputs[0].application.unwrap();
    assert_eq!((at.sample_index, at.dsp_sample), (0, 64));
    assert!(run.samples[..128].iter().all(|sample| *sample == 0.0));
    assert!(run.samples[128..].iter().all(|sample| *sample > 0.0));
    assert_eq!(replay(log, &[11, 29]), run.samples);
}

#[test]
fn command_capture_replay_uses_actual_graph_pcm_length_including_empty_clips() {
    for samples in [Vec::new(), vec![0.25; 32]] {
        let mut definition = SourceGraphDefinition::default();
        definition
            .node(
                1,
                SourceGraphNodeKind::Clip {
                    clip: "clip".into(),
                    channels: 1,
                    looping: false,
                    autoplay: true,
                },
            )
            .output("audio", GraphPin::new(1, "audio"))
            .output("finished", GraphPin::new(1, "finished"));
        // Buffered nodes use resident PCM length; advisory frame metadata may
        // be unknown. Replay must not introduce a stricter source contract.
        let clip = Arc::new(AudioClip::buffered(samples.into(), 48000, 1, 0, 0.0));
        let source = definition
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
            .unwrap();
        let mut run = Run::new();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.audio.play(&source, &PlayOptions::default()).unwrap();
        run.render(64);
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(log.status.unavailable, 0);
        assert_eq!(replay(log, &[7]), run.samples);
    }
}

#[test]
fn command_capture_stop_keeps_graph_inputs_in_an_already_captured_callback() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let voice = run
        .audio
        .play(&graph(0.5, "gain", 4), &PlayOptions::default())
        .unwrap();
    run.render(8);
    let mut block = capture.snapshot().render_blocks[0];
    block.render_block = 1;
    block.render_frame = 8;
    block.dsp_sample = 8;
    // Reserve the second callback explicitly to stop between its admission
    // and the graph's input polling, without a thread-scheduling race.
    let ticket = capture.shared.timeline.claim().unwrap();
    capture.stop();
    assert!(run.audio.capture_commands(Default::default()).is_err());
    run.audio
        .set_graph_value(voice, "gain", GraphValue::Float(0.25), 8)
        .unwrap();
    assert_eq!(capture.snapshot().status.accepted_graph_inputs, 1);
    assert_eq!(capture.snapshot().status.pending_render_blocks, 1);
    run.render(8);
    capture.shared.timeline.finish(ticket, block);
    let log = capture.snapshot();
    assert_eq!(log.status.pending_render_blocks, 0);
    assert_eq!(log.status.applied_graph_inputs, 1);
    assert_eq!(replay(log, &[5]), run.samples);
    run.audio
        .set_graph_value(voice, "gain", GraphValue::Float(1.0), 16)
        .unwrap();
    assert_eq!(capture.snapshot().status.accepted_graph_inputs, 1);
    let next = run.audio.capture_commands(Default::default()).unwrap();
    capture.stop();
    assert!(next.snapshot().status.recording);
}
