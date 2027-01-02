use acacia_audio_core::engine::AudioClipInternal;
use std::sync::Arc;

use crate::*;
use acacia_audio_core::AudioClip;
use acacia_audio_voice::voice::oscillator::AudioOscillatorOptions;

fn oscillator() -> AudioSourceGraphDefinition {
    let mut graph = AudioSourceGraphDefinition::default();
    graph
        .node(
            7,
            SourceGraphNodeKind::Input {
                name: "frequency".into(),
                signal: AudioGraphSignal::Float,
                default: Some(AudioGraphValue::Float(440.0)),
            },
        )
        .node(
            12,
            SourceGraphNodeKind::Oscillator {
                options: AudioOscillatorOptions::default(),
            },
        )
        .connect(AudioGraphPin::new(7, "out"), AudioGraphPin::new(12, "frequency"))
        .output("audio", AudioGraphPin::new(12, "audio"));
    graph
}

#[test]
fn builders_binary_and_toml_share_the_same_layout_and_values() {
    let graph = oscillator();
    let layout = graph.validate_assets(None, 48_000, |_| None).unwrap();
    assert_eq!(layout.execution_order, [7, 12]);
    assert_eq!(layout.inputs[0].name, "frequency");
    assert_eq!(layout.outputs[0].signal, AudioGraphSignal::Audio { channels: 1 });
    let binary = AudioSourceGraphDefinition::from_runtime_bytes(&graph.to_runtime_bytes().unwrap()).unwrap();
    let toml: AudioSourceGraphDefinition = toml::from_str(&toml::to_string(&graph).unwrap()).unwrap();
    for decoded in [binary, toml] {
        assert_eq!(decoded, graph);
        assert_eq!(decoded.validate_assets(None, 48_000, |_| None).unwrap(), layout);
    }
}

#[test]
fn invalid_connections_report_the_node_and_pin_without_installing() {
    let mut graph = oscillator();
    graph.connections[0].from = AudioGraphPin::new(12, "audio");
    let error = graph.validate(None).unwrap_err();
    assert_eq!(error.node, Some(12));
    assert_eq!(error.pin.as_deref(), Some("frequency"));
    assert!(error.message.contains("expected Float"));

    graph.connections[0].from = AudioGraphPin::new(999, "out");
    assert_eq!(graph.validate(None).unwrap_err().node, Some(999));
    graph.connections[0].from = AudioGraphPin::new(7, "missing");
    assert_eq!(graph.validate(None).unwrap_err().pin.as_deref(), Some("missing"));
    graph = oscillator();
    graph.connections.push(graph.connections[0].clone());
    assert!(graph.validate(None).unwrap_err().message.contains("more than one"));
    graph = oscillator();
    graph.node(12, SourceGraphNodeKind::OnStart);
    assert!(graph.validate(None).unwrap_err().message.contains("duplicate node"));
}

#[test]
fn feedback_needs_a_delay_on_every_cycle() {
    let mut graph = AudioSourceGraphDefinition::default();
    graph
        .node(
            1,
            SourceGraphNodeKind::Math {
                operation: GraphMath::Add,
            },
        )
        .node(
            2,
            SourceGraphNodeKind::Constant {
                value: AudioGraphValue::Float(1.0),
            },
        )
        .connect(AudioGraphPin::new(2, "out"), AudioGraphPin::new(1, "b"))
        .connect(AudioGraphPin::new(1, "out"), AudioGraphPin::new(1, "a"))
        .output("count", AudioGraphPin::new(1, "out"));
    assert!(graph.validate(None).unwrap_err().message.contains("zero-delay cycle"));
    graph.node(
        3,
        SourceGraphNodeKind::Delay {
            signal: AudioGraphSignal::Float,
            frames: 1,
        },
    );
    graph.connections[1].from = AudioGraphPin::new(3, "out");
    graph.connect(AudioGraphPin::new(1, "out"), AudioGraphPin::new(3, "in"));
    let layout = graph.validate(None).unwrap();
    assert_eq!(layout.execution_order, [2, 3, 1]);
    assert_eq!(layout.delay_samples, 1);
    graph.connections[1].from = AudioGraphPin::new(1, "out");
    assert!(graph.validate(None).unwrap_err().message.contains("zero-delay cycle"));
    graph.nodes[2].kind = SourceGraphNodeKind::Delay {
        signal: AudioGraphSignal::Float,
        frames: 0,
    };
    assert_eq!(graph.validate(None).unwrap_err().pin.as_deref(), Some("frames"));
}

#[test]
fn clips_resolve_before_installation_and_channels_match_exactly() {
    let mut graph = AudioSourceGraphDefinition::default();
    graph
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "take".into(),
                channels: 2,
                looping: false,
                autoplay: true,
            },
        )
        .output("audio", AudioGraphPin::new(1, "audio"));
    assert!(
        graph
            .validate_assets(None, 48_000, |_| None)
            .unwrap_err()
            .message
            .contains("missing")
    );
    let mono = Arc::new(AudioClip::buffered(
        Arc::from([0.0; 32]),
        48_000,
        1,
        32,
        32.0 / 48_000.0,
    ));
    let error = graph.validate_assets(None, 48_000, |_| Some(mono.clone())).unwrap_err();
    assert_eq!(error.pin.as_deref(), Some("channels"));
    let stereo = Arc::new(AudioClip::buffered(
        Arc::from([0.0; 32]),
        48_000,
        2,
        16,
        16.0 / 48_000.0,
    ));
    graph
        .validate_assets(None, 48_000, |name| (name == "take").then(|| stereo.clone()))
        .unwrap();
    let malformed = Arc::new(AudioClip::buffered(Arc::from([0.0; 31]), 48_000, 2, 16, 1.0));
    assert!(
        graph
            .validate_assets(None, 48_000, |_| Some(malformed.clone()))
            .is_err()
    );
    assert!(oscillator().validate_assets(None, 800, |_| None).is_err());
    assert!(graph.validate_assets(None, 0, |_| None).is_err());
}

#[test]
fn layout_defaults_and_storage_bounds_fail_before_allocating_render_state() {
    let mut graph = oscillator();
    graph.nodes[0].kind = SourceGraphNodeKind::Input {
        name: "frequency".into(),
        signal: AudioGraphSignal::Float,
        default: Some(AudioGraphValue::Boolean(true)),
    };
    assert_eq!(graph.validate(None).unwrap_err().pin.as_deref(), Some("default"));
    graph = oscillator();
    graph.nodes[0].kind = SourceGraphNodeKind::Constant {
        value: AudioGraphValue::Float(f32::NAN),
    };
    assert!(graph.validate(None).is_err());
    graph = oscillator();
    graph.node(
        13,
        SourceGraphNodeKind::Gain {
            channels: 65,
            gain: 1.0,
        },
    );
    assert_eq!(graph.validate(None).unwrap_err().pin.as_deref(), Some("channels"));
    graph.nodes.pop();
    graph.node(13, SourceGraphNodeKind::Gain { channels: 1, gain: 1.0 });
    assert_eq!(graph.validate(None).unwrap_err().pin.as_deref(), Some("audio"));
    graph.nodes.pop();
    graph.node(
        13,
        SourceGraphNodeKind::Delay {
            signal: AudioGraphSignal::Audio { channels: 2 },
            frames: u32::MAX,
        },
    );
    assert_eq!(graph.validate(None).unwrap_err().pin.as_deref(), Some("frames"));
    graph.nodes.pop();
    graph.output("audio", AudioGraphPin::new(7, "out"));
    assert!(graph.validate(None).unwrap_err().message.contains("unique"));
}

#[test]
fn unknown_nodes_and_unrecognized_fields_are_not_silently_ignored() {
    let text = toml::to_string(&oscillator()).unwrap();
    assert!(toml::from_str::<AudioSourceGraphDefinition>(&text.replace("oscillator", "unsupported")).is_err());
    assert!(toml::from_str::<AudioSourceGraphDefinition>(&text.replace("frequency =", "frequncy =")).is_err());
    let mut graph = oscillator();
    graph.nodes[0].kind = SourceGraphNodeKind::Input {
        name: "frequency".into(),
        signal: AudioGraphSignal::Trigger,
        default: Some(AudioGraphValue::Float(1.0)),
    };
    assert_eq!(graph.validate(None).unwrap_err().pin.as_deref(), Some("default"));
}

#[cfg(feature = "convolution")]
#[test]
fn a_convolution_impulse_response_resolves_like_a_clip() {
    use acacia_audio_effects::AudioEffectConfig;
    let mut graph = oscillator();
    graph.outputs.clear();
    graph
        .node(
            20,
            SourceGraphNodeKind::Effect {
                effect: AudioEffectConfig::ConvolutionReverb {
                    ir: "hall".into(),
                    mix: 1.0,
                    gain_db: 0.0,
                }
                .into(),
                channels: 1,
            },
        )
        .connect(AudioGraphPin::new(12, "audio"), AudioGraphPin::new(20, "audio"))
        .output("audio", AudioGraphPin::new(20, "audio"));
    let error = graph.validate_assets(None, 48_000, |_| None).unwrap_err();
    assert_eq!(error.node, Some(20));
    assert_eq!(error.pin.as_deref(), Some("effect.ir"));
    let impulse = Arc::new(AudioClip::buffered(
        Arc::from([1.0, 0.5, 0.25, 0.0]),
        48_000,
        1,
        4,
        4.0 / 48_000.0,
    ));
    graph
        .validate_assets(None, 48_000, |name| (name == "hall").then(|| impulse.clone()))
        .unwrap();
}

#[test]
fn a_bound_subgraph_input_takes_only_its_own_signal() {
    let mut parent = AudioSourceGraphDefinition::default();
    parent
        .node(
            1,
            SourceGraphNodeKind::Constant {
                value: AudioGraphValue::Float(220.0),
            },
        )
        .node(
            2,
            SourceGraphNodeKind::Constant {
                value: AudioGraphValue::Integer(220),
            },
        );
    let bind = |node| std::collections::BTreeMap::from([("frequency".to_string(), AudioGraphPin::new(node, "out"))]);
    let before = parent.clone();
    let error = parent
        .compose("lead", &oscillator(), &bind(2), &GraphPreset::new())
        .unwrap_err();
    assert!(error.message.contains("different signal type"), "{}", error.message);
    assert_eq!(parent, before);
    let composition = parent
        .compose("lead", &oscillator(), &bind(1), &GraphPreset::new())
        .unwrap();
    assert!(composition.outputs.contains_key("audio"));
}
