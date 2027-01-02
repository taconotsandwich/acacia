use crate::AudioState;
#[cfg(test)]
use crate::source_graph::AudioSourceGraphDefinition;
#[cfg(test)]
use crate::source_graph::SourceGraphNodeKind as Kind;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer::{config::AudioMixerSettings, state::options::AudioPlayOptions};
#[cfg(test)]
use acacia_audio_source_graph::AudioGraphPin;
#[cfg(test)]
use acacia_audio_source_graph::AudioGraphSignal;
#[cfg(test)]
use acacia_audio_source_graph::AudioGraphValue;
use acacia_audio_source_graph::AudioSourceGraphOptions;
use acacia_audio_source_graph::engine::SourceGraphDefinitionInternal as _;
use std::collections::BTreeMap;

fn processor() -> AudioSourceGraphDefinition {
    let mut graph = AudioSourceGraphDefinition::default();
    graph
        .node(
            1,
            Kind::Input {
                name: "audio".into(),
                signal: AudioGraphSignal::Audio { channels: 1 },
                default: None,
            },
        )
        .node(
            2,
            Kind::Input {
                name: "gain".into(),
                signal: AudioGraphSignal::Float,
                default: Some(AudioGraphValue::Float(1.0)),
            },
        )
        .node(3, Kind::Gain { channels: 1, gain: 1.0 })
        .node(
            4,
            Kind::Delay {
                signal: AudioGraphSignal::Audio { channels: 1 },
                frames: 2,
            },
        )
        .connect(AudioGraphPin::new(1, "out"), AudioGraphPin::new(3, "audio"))
        .connect(AudioGraphPin::new(2, "out"), AudioGraphPin::new(3, "gain"))
        .connect(AudioGraphPin::new(3, "audio"), AudioGraphPin::new(4, "in"))
        .output("audio", AudioGraphPin::new(4, "out"));
    graph
}

#[test]
fn repeated_composition_keeps_presets_and_delay_state_independent() {
    let child = processor();
    let original = child.clone();
    let mut parent = AudioSourceGraphDefinition::default();
    parent.node(
        u32::MAX,
        Kind::Clip {
            clip: "one".into(),
            channels: 1,
            looping: true,
            autoplay: true,
        },
    );
    let mut outputs = Vec::new();
    for (name, gain) in [("first", 0.25), ("second", 0.5)] {
        let inserted = parent
            .compose(
                name,
                &child,
                &BTreeMap::from([("audio".into(), AudioGraphPin::new(u32::MAX, "audio"))]),
                &BTreeMap::from([("gain".into(), AudioGraphValue::Float(gain))]),
            )
            .unwrap();
        assert_eq!(inserted.inputs["gain"], format!("{name}.gain"));
        outputs.push(inserted.outputs["audio"].clone());
    }
    parent
        .node(30, Kind::Mix { channels: 1, inputs: 2 })
        .connect(outputs[0].clone(), AudioGraphPin::new(30, "in_0"))
        .connect(outputs[1].clone(), AudioGraphPin::new(30, "in_1"))
        .output("audio", AudioGraphPin::new(30, "audio"));
    assert_eq!(child, original);
    assert_eq!(parent.validate(None).unwrap().delay_samples, 4);
    assert_eq!(
        AudioSourceGraphDefinition::from_runtime_bytes(&parent.to_runtime_bytes().unwrap()).unwrap(),
        parent
    );
    let graph = parent
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48_000,
            AudioSourceGraphOptions::default(),
            |_| {
                Some(std::sync::Arc::new(acacia_audio_core::AudioClip::buffered(
                    std::sync::Arc::from([1.0; 16]),
                    48_000,
                    1,
                    16,
                    16.0 / 48_000.0,
                )))
            },
        )
        .unwrap();
    let config = AudioMixerSettings {
        mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(tx, &config);
    let mut mixer = acacia_audio_mixer::mixer::state::MixerEngine::new_from_config(&config);
    let voice = audio.play(&graph, &AudioPlayOptions::default()).unwrap();
    audio
        .set_graph_value(voice, "first.gain", AudioGraphValue::Float(0.0), 4)
        .unwrap();
    let mut output = [0.0; 10];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        mixer.apply_command(rx.recv().unwrap()).unwrap();
        mixer.render(&mut output, 10, 1, 48_000);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(output, [0.0, 0.0, 0.75, 0.75, 0.75, 0.75, 0.5, 0.5, 0.5, 0.5]);
}

#[test]
fn composed_outputs_can_forward_bound_values_and_triggers() {
    for (kind, signal) in [
        (Kind::OnStart, AudioGraphSignal::Trigger),
        (
            Kind::Constant {
                value: AudioGraphValue::Integer(9),
            },
            AudioGraphSignal::Integer,
        ),
    ] {
        let mut parent = AudioSourceGraphDefinition::default();
        parent.node(7, kind);
        let mut child = AudioSourceGraphDefinition::default();
        child
            .node(
                1,
                Kind::Input {
                    name: "in".into(),
                    signal,
                    default: None,
                },
            )
            .output("out", AudioGraphPin::new(1, "out"));
        let composition = parent
            .compose(
                "forward",
                &child,
                &BTreeMap::from([("in".into(), AudioGraphPin::new(7, "out"))]),
                &BTreeMap::new(),
            )
            .unwrap();
        assert_eq!(composition.outputs["out"], AudioGraphPin::new(7, "out"));
        assert!(composition.inputs.is_empty());
        assert!(composition.nodes.is_empty());
        parent.output("out", composition.outputs["out"].clone());
        parent.validate(None).unwrap();
    }
}

#[test]
fn composition_errors_are_transactional_and_presets_are_typed() {
    let child = processor();
    let mut parent = AudioSourceGraphDefinition::default();
    parent
        .node(
            1,
            Kind::Oscillator {
                options: Default::default(),
            },
        )
        .node(
            2,
            Kind::Constant {
                value: AudioGraphValue::Boolean(true),
            },
        )
        .output("audio", AudioGraphPin::new(1, "audio"));
    let original = parent.clone();
    for (bindings, preset) in [
        (BTreeMap::new(), BTreeMap::new()),
        (
            BTreeMap::from([("unknown".into(), AudioGraphPin::new(1, "audio"))]),
            BTreeMap::new(),
        ),
        (
            BTreeMap::from([("audio".into(), AudioGraphPin::new(2, "out"))]),
            BTreeMap::new(),
        ),
        (
            BTreeMap::from([("audio".into(), AudioGraphPin::new(1, "missing"))]),
            BTreeMap::new(),
        ),
        (
            BTreeMap::new(),
            BTreeMap::from([("gain".into(), AudioGraphValue::Integer(2))]),
        ),
        (
            BTreeMap::new(),
            BTreeMap::from([("gain".into(), AudioGraphValue::Float(f32::NAN))]),
        ),
        (
            BTreeMap::new(),
            BTreeMap::from([("missing".into(), AudioGraphValue::Boolean(true))]),
        ),
    ] {
        assert!(parent.compose("test", &child, &bindings, &preset).is_err());
        assert_eq!(parent, original);
    }
    let bindings = BTreeMap::from([("audio".into(), AudioGraphPin::new(1, "audio"))]);
    parent.compose("test", &child, &bindings, &BTreeMap::new()).unwrap();
    let original = parent.clone();
    assert!(parent.compose("test", &child, &bindings, &BTreeMap::new()).is_err());
    assert_eq!(parent, original);
    let preset = parent
        .with_preset(&BTreeMap::from([("test.gain".into(), AudioGraphValue::Float(0.5))]))
        .unwrap();
    assert_ne!(preset, parent);
    assert_eq!(parent, original);
}
