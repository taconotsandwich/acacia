#[cfg(feature = "wav")]
use acacia_audio_core::AudioCodec;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_source_graph::engine::SourceGraphDefinitionInternal as _;
#[cfg(feature = "wav")]
use acacia_audio_voice::voice::stream::streaming_voice_with_latency;

use crate::command_capture::RecordedAudioCommand;
use crate::command_capture::RecordedSource;
use crate::source_graph::AudioSourceGraphDefinition;
use crate::source_graph::SourceGraphNodeKind;
use acacia_audio_core::clip::AudioWaveform;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_effects::effects::AudioEffectKind;
use acacia_audio_effects::effects::AudioProcessorSnapshotError;
use acacia_audio_source_graph::AudioGraphPin;
use acacia_audio_source_graph::AudioGraphSignal;
use acacia_audio_source_graph::AudioGraphValue;
use acacia_audio_source_graph::AudioSourceGraph;
use acacia_audio_source_graph::AudioSourceGraphOptions;
use acacia_audio_voice::voice::granular::AudioGranularOptions;
use acacia_audio_voice::voice::oscillator::AudioOscillatorOptions;

use super::*;
use acacia_audio_source_graph::engine::GraphRenderer;
use acacia_audio_source_graph::engine::replacement::GraphVoice;
use acacia_audio_source_graph::engine::replacement::GraphVoiceInternal;
use std::sync::Arc;

fn prepare(definition: &AudioSourceGraphDefinition) -> AudioSourceGraph {
    let clip = Arc::new(clip());
    let impulse = Arc::new(AudioClip::buffered(
        super::streams::pcm(127, 1).into(),
        48000,
        1,
        127,
        127.0 / 48000.0,
    ));
    definition
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48000,
            AudioSourceGraphOptions {
                tail_seconds: 0.01,
                ..Default::default()
            },
            |name| Some(Arc::clone(if name == "tone" { &clip } else { &impulse })),
        )
        .unwrap()
}

fn edge(definition: &mut AudioSourceGraphDefinition, from: u32, out: &str, to: u32, input: &str) {
    definition.connect(AudioGraphPin::new(from, out), AudioGraphPin::new(to, input));
}

fn oscillator(waveform: AudioWaveform) -> AudioSourceGraphDefinition {
    let mut definition = AudioSourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Oscillator {
                options: AudioOscillatorOptions {
                    waveform,
                    ..Default::default()
                },
            },
        )
        .node(
            2,
            SourceGraphNodeKind::Input {
                name: "frequency".into(),
                signal: AudioGraphSignal::Float,
                default: Some(AudioGraphValue::Float(417.31)),
            },
        );
    edge(&mut definition, 2, "out", 1, "frequency");
    definition.output("audio", AudioGraphPin::new(1, "audio"));
    definition
}

fn round_trip(source: &AudioSourceGraph, original: &mut GraphRenderer) {
    for sample in 0..271 {
        original.sample(sample, 0.791, &mut [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS]);
    }
    let size = original.snapshot_size().unwrap();
    let mut bytes = vec![0; size];
    let mut writer = std::io::Cursor::new(bytes.as_mut_slice());
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert_eq!(original.snapshot_size().unwrap(), size);
        assert_eq!(original.write_snapshot(&mut writer).unwrap(), size);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let mut restored = acacia_audio_mixer::graph_runtime::instantiate_source_graph(
        source,
        None,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    restored.load_snapshot(&bytes).unwrap();
    for sample in 271..2501 {
        if sample == 2101 {
            original.begin_tail();
            restored.begin_tail();
        }
        let speed = if sample < 919 { 1.319 } else { 0.713 };
        let mut expected = [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS];
        let mut actual = [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS];
        let expected_end = original.sample(sample, speed, &mut expected);
        let actual_end = restored.sample(sample, speed, &mut actual);
        assert_eq!(actual.map(f32::to_bits), expected.map(f32::to_bits), "sample {sample}");
        assert_eq!(actual_end, expected_end);
    }
    let mut trailing = bytes.clone();
    trailing.push(0);
    for invalid in [&bytes[..bytes.len() - 1], &[], &trailing] {
        assert!(
            acacia_audio_mixer::graph_runtime::instantiate_source_graph(
                source,
                None,
                &acacia_audio_core::AudioMemory::default()
            )
            .unwrap()
            .load_snapshot(invalid)
            .is_err()
        );
    }
}

#[test]
fn command_capture_graph_history_preserves_oscillators_and_every_builtin_effect() {
    for waveform in [
        AudioWaveform::Sine,
        AudioWaveform::Square,
        AudioWaveform::Triangle,
        AudioWaveform::Sawtooth,
        AudioWaveform::Noise,
    ] {
        let source = prepare(&oscillator(waveform));
        round_trip(
            &source,
            &mut acacia_audio_mixer::graph_runtime::instantiate_source_graph(
                &source,
                None,
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap(),
        );
    }
    for &kind in AudioEffectKind::ALL {
        let Ok(effect) = AudioEffectConfig::for_kind(kind) else {
            continue;
        };
        let mut definition = oscillator(AudioWaveform::Sine);
        definition.node(
            3,
            SourceGraphNodeKind::Effect {
                effect: effect.into(),
                channels: 1,
            },
        );
        edge(&mut definition, 1, "audio", 3, "audio");
        definition.outputs.clear();
        definition.output("audio", AudioGraphPin::new(3, "audio"));
        let source = prepare(&definition);
        round_trip(
            &source,
            &mut acacia_audio_mixer::graph_runtime::instantiate_source_graph(
                &source,
                None,
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap(),
        );
    }
}

#[test]
fn command_capture_graph_history_preserves_typed_delays_hold_and_trigger_phase() {
    let mut definition = oscillator(AudioWaveform::Sawtooth);
    definition
        .node(
            3,
            SourceGraphNodeKind::Interval {
                seconds: 17.0 / 48000.0,
            },
        )
        .node(4, SourceGraphNodeKind::OnStart)
        .node(5, SourceGraphNodeKind::TriggerMerge { inputs: 2 })
        .node(
            6,
            SourceGraphNodeKind::SampleHold {
                initial: AudioGraphValue::Float(0.0),
            },
        )
        .node(
            7,
            SourceGraphNodeKind::Delay {
                signal: AudioGraphSignal::Audio { channels: 1 },
                frames: 37,
            },
        );
    edge(&mut definition, 3, "out", 5, "in_0");
    edge(&mut definition, 4, "out", 5, "in_1");
    edge(&mut definition, 5, "out", 6, "trigger");
    edge(&mut definition, 1, "value", 6, "value");
    edge(&mut definition, 1, "audio", 7, "in");
    for (id, value) in [
        (10, AudioGraphValue::Integer(i32::MIN)),
        (20, AudioGraphValue::Boolean(true)),
        (30, AudioGraphValue::Float(-0.0)),
    ] {
        definition.node(id, SourceGraphNodeKind::Constant { value }).node(
            id + 1,
            SourceGraphNodeKind::Delay {
                signal: value.signal(),
                frames: 19,
            },
        );
        edge(&mut definition, id, "out", id + 1, "in");
    }
    definition.node(
        40,
        SourceGraphNodeKind::Delay {
            signal: AudioGraphSignal::Trigger,
            frames: 11,
        },
    );
    edge(&mut definition, 5, "out", 40, "in");
    definition.outputs.clear();
    definition.output("audio", AudioGraphPin::new(7, "out"));
    let source = prepare(&definition);
    round_trip(
        &source,
        &mut acacia_audio_mixer::graph_runtime::instantiate_source_graph(
            &source,
            None,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap(),
    );
}

#[test]
fn command_capture_graph_history_preserves_fractional_clips_grains_and_tail_drain() {
    for granular in [false, true] {
        let mut definition = AudioSourceGraphDefinition::default();
        definition.node(
            1,
            if granular {
                SourceGraphNodeKind::Granular {
                    clip: "tone".into(),
                    autoplay: true,
                    options: AudioGranularOptions {
                        grains_per_second: 713.0,
                        grain_seconds: 0.013,
                        pitch_spread_semitones: 7.0,
                        position_spread_seconds: 0.002,
                        seed: 719,
                        ..Default::default()
                    },
                }
            } else {
                SourceGraphNodeKind::Clip {
                    clip: "tone".into(),
                    channels: 1,
                    looping: true,
                    autoplay: true,
                }
            },
        );
        definition.output("audio", AudioGraphPin::new(1, "audio"));
        let source = prepare(&definition);
        round_trip(
            &source,
            &mut acacia_audio_mixer::graph_runtime::instantiate_source_graph(
                &source,
                None,
                &acacia_audio_core::AudioMemory::default(),
            )
            .unwrap(),
        );
        let mut draining = acacia_audio_mixer::graph_runtime::instantiate_source_graph(
            &source,
            None,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap();
        for sample in 0..193 {
            draining.sample(sample, 1.0, &mut [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS]);
        }
        draining.begin_tail();
        round_trip(&source, &mut draining);
    }
}

#[test]
fn command_capture_replays_already_processed_graph_commands_and_subsequent_controls() {
    let mut run = Run::new();
    let source = prepare(&oscillator(AudioWaveform::Sawtooth));
    let mut renderer = run.audio.prepare_graph(&source).unwrap();
    let mut control = renderer.control.take().unwrap();
    control
        .send("frequency", Some(AudioGraphValue::Float(973.713)), 0)
        .unwrap();
    for sample in 0..211 {
        renderer.sample(sample, 0.791, &mut [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS]);
    }
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.audio
        .try_send(AudioCommand::PlaySourceGraph {
            voice_id: AudioVoiceId::from_raw(41),
            graph: GraphVoice::new(renderer).unwrap(),
            start: VoiceStart::default(),
        })
        .unwrap();
    run.render(71);
    control
        .send("frequency", Some(AudioGraphValue::Float(317.1)), 73)
        .unwrap();
    run.render(311);
    let log = super::streams::finish(run, capture);
    assert!(log.commands.iter().any(|record| matches!(&record.command,
        RecordedAudioCommand::Playback { playback } if matches!(&playback.source,
            RecordedSource::Graph { graph, .. } if graph.history.is_some()))));
    assert_eq!(log.graph_inputs[0].application.unwrap().sample_index, 284);
}

#[test]
fn command_capture_graph_history_preserves_pending_controls_without_releasing_credits() {
    let source = prepare(&oscillator(AudioWaveform::Sine));
    let mut renderer = acacia_audio_mixer::graph_runtime::instantiate_source_graph(
        &source,
        None,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    renderer.sample(0, 1.0, &mut [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS]);
    renderer
        .control
        .as_mut()
        .unwrap()
        .send("frequency", Some(AudioGraphValue::Float(1000.0)), 1000)
        .unwrap();
    assert!(matches!(
        renderer.snapshot_size(),
        Err(AudioProcessorSnapshotError::Unsupported)
    ));
    renderer.prepare_capture();
    round_trip(&source, &mut renderer);
}

#[cfg(feature = "wav")]
#[test]
fn command_capture_graph_history_preserves_already_read_stream_nodes() {
    let mut run = Run::new();
    let clip = Arc::new(acacia_audio_core::engine::streaming_clip(
        Default::default(),
        AudioCodec::Wav,
        24000,
        2,
        6000,
        0.25,
    ));
    let mut definition = AudioSourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "stream".into(),
                channels: 2,
                looping: false,
                autoplay: true,
            },
        )
        .output("audio", AudioGraphPin::new(1, "audio"));
    let source = definition
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48000,
            AudioSourceGraphOptions::default(),
            |_| Some(Arc::clone(&clip)),
        )
        .unwrap();
    let (mut producer, stream) = streaming_voice_with_latency(24000, 2, 120).unwrap();
    producer.write_interleaved(&super::streams::pcm(2300, 2));
    producer.prime();
    let mut stream = Some(stream);
    let mut renderer = source
        .0
        .instantiate_clips(
            &acacia_audio_core::AudioMemory::default(),
            &mut |_, clip, looping, autoplay| {
                acacia_audio_mixer::mixer::state::render::graph_clip::MixerGraphClip::with_source(
                    clip,
                    48000,
                    looping,
                    autoplay,
                    &acacia_audio_core::AudioMemory::default(),
                    || {
                        Ok(acacia_audio_mixer::mixer::state::VoiceSampleSource::Stream(
                            stream.take().unwrap().claim(),
                        ))
                    },
                )
                .map(|clip| clip as Box<dyn acacia_audio_source_graph::engine::clip::GraphClip>)
            },
        )
        .unwrap();
    renderer.control.take();
    for sample in 0..213 {
        renderer.sample(sample, 0.713, &mut [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS]);
    }
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.audio
        .try_send(AudioCommand::PlaySourceGraph {
            voice_id: AudioVoiceId::from_raw(41),
            graph: GraphVoice::new(renderer).unwrap(),
            start: VoiceStart::default(),
        })
        .unwrap();
    run.render(117);
    producer.flush_with_test_hook(|| run.render(17));
    producer.write_interleaved(&super::streams::pcm(1300, 2));
    producer.finish();
    run.render(3701);
    super::streams::finish(run, capture);
}
