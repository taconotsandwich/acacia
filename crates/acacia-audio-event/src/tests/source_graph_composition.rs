use super::*;
use acacia_audio_device::AudioState;
#[cfg(test)]
use acacia_audio_device::source_graph::SourceGraphDefinition;
#[cfg(test)]
use acacia_audio_device::source_graph::SourceGraphNodeKind as Kind;
#[cfg(test)]
use acacia_audio_mixer::source_graph::GraphPin;
#[cfg(test)]
use acacia_audio_mixer::source_graph::GraphSignal;
#[cfg(test)]
use acacia_audio_mixer::source_graph::GraphValue;
use acacia_audio_mixer::{
    config::AudioConfig, source_graph::SourceGraphOptions, state::options::PlayOptions,
};

fn processor() -> SourceGraphDefinition {
    let mut graph = SourceGraphDefinition::default();
    graph
        .node(
            1,
            Kind::Input {
                name: "audio".into(),
                signal: GraphSignal::Audio { channels: 1 },
                default: None,
            },
        )
        .node(
            2,
            Kind::Input {
                name: "gain".into(),
                signal: GraphSignal::Float,
                default: Some(GraphValue::Float(1.0)),
            },
        )
        .node(
            3,
            Kind::Gain {
                channels: 1,
                gain: 1.0,
            },
        )
        .node(
            4,
            Kind::Delay {
                signal: GraphSignal::Audio { channels: 1 },
                frames: 2,
            },
        )
        .connect(GraphPin::new(1, "out"), GraphPin::new(3, "audio"))
        .connect(GraphPin::new(2, "out"), GraphPin::new(3, "gain"))
        .connect(GraphPin::new(3, "audio"), GraphPin::new(4, "in"))
        .output("audio", GraphPin::new(4, "out"));
    graph
}

#[test]
fn repeated_composition_keeps_presets_and_delay_state_independent() {
    let child = processor();
    let original = child.clone();
    let mut parent = SourceGraphDefinition::default();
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
                &BTreeMap::from([("audio".into(), GraphPin::new(u32::MAX, "audio"))]),
                &BTreeMap::from([("gain".into(), GraphValue::Float(gain))]),
            )
            .unwrap();
        assert_eq!(inserted.inputs["gain"], format!("{name}.gain"));
        outputs.push(inserted.outputs["audio"].clone());
    }
    parent
        .node(
            30,
            Kind::Mix {
                channels: 1,
                inputs: 2,
            },
        )
        .connect(outputs[0].clone(), GraphPin::new(30, "in_0"))
        .connect(outputs[1].clone(), GraphPin::new(30, "in_1"))
        .output("audio", GraphPin::new(30, "audio"));
    assert_eq!(child, original);
    assert_eq!(parent.validate(None).unwrap().delay_samples, 4);
    assert_eq!(
        SourceGraphDefinition::from_runtime_bytes(&parent.to_runtime_bytes().unwrap()).unwrap(),
        parent
    );
    let graph = parent
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48_000,
            SourceGraphOptions::default(),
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
    let config = AudioConfig {
        mix_layout: Some(acacia_audio_core::SpeakerLayout::mono()),
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(tx, &config);
    let mut mixer = acacia_audio_mixer::mixer::state::MixerEngine::new_from_config(&config);
    let voice = audio.play(&graph, &PlayOptions::default()).unwrap();
    audio
        .set_graph_value(voice, "first.gain", GraphValue::Float(0.0), 4)
        .unwrap();
    let mut output = [0.0; 10];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        mixer.apply_command(rx.recv().unwrap()).unwrap();
        mixer.render(&mut output, 10, 1, 48_000);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(
        output,
        [0.0, 0.0, 0.75, 0.75, 0.75, 0.75, 0.5, 0.5, 0.5, 0.5]
    );
}

#[test]
fn composed_outputs_can_forward_bound_values_and_triggers() {
    for (kind, signal) in [
        (Kind::OnStart, GraphSignal::Trigger),
        (
            Kind::Constant {
                value: GraphValue::Integer(9),
            },
            GraphSignal::Integer,
        ),
    ] {
        let mut parent = SourceGraphDefinition::default();
        parent.node(7, kind);
        let mut child = SourceGraphDefinition::default();
        child
            .node(
                1,
                Kind::Input {
                    name: "in".into(),
                    signal,
                    default: None,
                },
            )
            .output("out", GraphPin::new(1, "out"));
        let composition = parent
            .compose(
                "forward",
                &child,
                &BTreeMap::from([("in".into(), GraphPin::new(7, "out"))]),
                &BTreeMap::new(),
            )
            .unwrap();
        assert_eq!(composition.outputs["out"], GraphPin::new(7, "out"));
        assert!(composition.inputs.is_empty());
        assert!(composition.nodes.is_empty());
        parent.output("out", composition.outputs["out"].clone());
        parent.validate(None).unwrap();
    }
}

#[test]
fn composition_errors_are_transactional_and_presets_are_typed() {
    let child = processor();
    let mut parent = SourceGraphDefinition::default();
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
                value: GraphValue::Boolean(true),
            },
        )
        .output("audio", GraphPin::new(1, "audio"));
    let original = parent.clone();
    for (bindings, preset) in [
        (BTreeMap::new(), BTreeMap::new()),
        (
            BTreeMap::from([("unknown".into(), GraphPin::new(1, "audio"))]),
            BTreeMap::new(),
        ),
        (
            BTreeMap::from([("audio".into(), GraphPin::new(2, "out"))]),
            BTreeMap::new(),
        ),
        (
            BTreeMap::from([("audio".into(), GraphPin::new(1, "missing"))]),
            BTreeMap::new(),
        ),
        (
            BTreeMap::new(),
            BTreeMap::from([("gain".into(), GraphValue::Integer(2))]),
        ),
        (
            BTreeMap::new(),
            BTreeMap::from([("gain".into(), GraphValue::Float(f32::NAN))]),
        ),
        (
            BTreeMap::new(),
            BTreeMap::from([("missing".into(), GraphValue::Boolean(true))]),
        ),
    ] {
        assert!(parent.compose("test", &child, &bindings, &preset).is_err());
        assert_eq!(parent, original);
    }
    let bindings = BTreeMap::from([("audio".into(), GraphPin::new(1, "audio"))]);
    parent
        .compose("test", &child, &bindings, &BTreeMap::new())
        .unwrap();
    let original = parent.clone();
    assert!(
        parent
            .compose("test", &child, &bindings, &BTreeMap::new())
            .is_err()
    );
    assert_eq!(parent, original);
    let preset = parent
        .with_preset(&BTreeMap::from([(
            "test.gain".into(),
            GraphValue::Float(0.5),
        )]))
        .unwrap();
    assert_ne!(preset, parent);
    assert_eq!(parent, original);
}
