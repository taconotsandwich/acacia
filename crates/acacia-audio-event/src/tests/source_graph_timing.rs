use acacia_audio_device::source_graph::SourceGraphDefinition;
use acacia_audio_device::source_graph::SourceGraphNodeKind;
use acacia_audio_mixer::source_graph::GraphMath;
use acacia_audio_mixer::source_graph::GraphSignal;
use acacia_audio_mixer::source_graph::GraphValue;
use acacia_audio_mixer::state::options::PlayOptions;

use super::*;

#[test]
fn graph_start_interval_merge_gate_and_sample_hold_retrigger_on_exact_frames() {
    let mut definition = SourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "pulse".into(),
                channels: 1,
                looping: false,
                autoplay: false,
            },
        )
        .node(2, SourceGraphNodeKind::OnStart)
        .node(
            3,
            SourceGraphNodeKind::Interval {
                seconds: 2.0 / 48_000.0,
            },
        )
        .node(4, SourceGraphNodeKind::TriggerMerge { inputs: 2 })
        .node(
            5,
            SourceGraphNodeKind::Input {
                name: "enabled".into(),
                signal: GraphSignal::Boolean,
                default: Some(GraphValue::Boolean(true)),
            },
        )
        .node(6, SourceGraphNodeKind::TriggerGate)
        .node(
            7,
            SourceGraphNodeKind::Input {
                name: "gain".into(),
                signal: GraphSignal::Float,
                default: Some(GraphValue::Float(1.0)),
            },
        )
        .node(
            8,
            SourceGraphNodeKind::SampleHold {
                initial: GraphValue::Float(0.0),
            },
        )
        .node(
            9,
            SourceGraphNodeKind::Gain {
                channels: 1,
                gain: 1.0,
            },
        )
        .connect(pin(2, "out"), pin(4, "in_0"))
        .connect(pin(3, "out"), pin(4, "in_1"))
        .connect(pin(4, "out"), pin(6, "trigger"))
        .connect(pin(5, "out"), pin(6, "enabled"))
        .connect(pin(6, "out"), pin(1, "play"))
        .connect(pin(6, "out"), pin(8, "trigger"))
        .connect(pin(7, "out"), pin(8, "value"))
        .connect(pin(8, "out"), pin(9, "gain"))
        .connect(pin(1, "audio"), pin(9, "audio"))
        .output("audio", pin(9, "audio"));
    let program = definition
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48_000,
            options(0),
            |_| Some(clip(&[0.1, 0.2, 0.3, 0.4], 1)),
        )
        .unwrap();
    let (mut audio, mut mixer, rx) = engine();
    let voice = audio.play(&program, &PlayOptions::default()).unwrap();
    audio
        .set_graph_value(voice, "gain", GraphValue::Float(0.5), 3)
        .unwrap();
    audio
        .set_graph_value(voice, "enabled", GraphValue::Boolean(false), 5)
        .unwrap();
    apply(&mut mixer, &rx);
    let mut output = [0.0; 12];
    render(&mut mixer, &mut output);
    assert_eq!(
        output,
        [0.1, 0.2, 0.1, 0.2, 0.05, 0.1, 0.15, 0.2, 0.0, 0.0, 0.0, 0.0]
    );
}

#[test]
fn graph_math_comparison_and_select_keep_types_and_sanitize_overflow() {
    for (operation, a, b, result) in [
        (GraphMath::Add, 2.0, 3.0, 5.0),
        (GraphMath::Subtract, 2.0, 3.0, -1.0),
        (GraphMath::Multiply, 2.0, 3.0, 6.0),
        (GraphMath::Divide, 3.0, 2.0, 1.5),
        (GraphMath::Divide, 3.0, 0.0, 0.0),
        (GraphMath::Minimum, 2.0, 3.0, 2.0),
        (GraphMath::Maximum, 2.0, 3.0, 3.0),
        (GraphMath::Multiply, f32::MAX, f32::MAX, 0.0),
    ] {
        let mut definition = SourceGraphDefinition::default();
        definition
            .node(
                1,
                SourceGraphNodeKind::Clip {
                    clip: "one".into(),
                    channels: 1,
                    looping: true,
                    autoplay: true,
                },
            )
            .node(
                2,
                SourceGraphNodeKind::Constant {
                    value: GraphValue::Float(a),
                },
            )
            .node(
                3,
                SourceGraphNodeKind::Constant {
                    value: GraphValue::Float(b),
                },
            )
            .node(4, SourceGraphNodeKind::Math { operation })
            .node(5, SourceGraphNodeKind::Greater)
            .node(
                6,
                SourceGraphNodeKind::Select {
                    signal: GraphSignal::Float,
                },
            )
            .node(
                7,
                SourceGraphNodeKind::Gain {
                    channels: 1,
                    gain: 1.0,
                },
            )
            .node(
                8,
                SourceGraphNodeKind::Constant {
                    value: GraphValue::Float(0.0),
                },
            )
            .node(
                9,
                SourceGraphNodeKind::Gain {
                    channels: 1,
                    gain: 1.0,
                },
            )
            .node(
                10,
                SourceGraphNodeKind::Mix {
                    channels: 1,
                    inputs: 2,
                },
            )
            .connect(pin(2, "out"), pin(4, "a"))
            .connect(pin(3, "out"), pin(4, "b"))
            .connect(pin(2, "out"), pin(5, "a"))
            .connect(pin(3, "out"), pin(5, "b"))
            .connect(pin(5, "out"), pin(6, "condition"))
            .connect(pin(4, "out"), pin(6, "a"))
            .connect(pin(8, "out"), pin(6, "b"))
            .connect(pin(6, "out"), pin(7, "gain"))
            .connect(pin(1, "audio"), pin(7, "audio"))
            .connect(pin(1, "audio"), pin(9, "audio"))
            .connect(pin(4, "out"), pin(9, "gain"))
            .connect(pin(7, "audio"), pin(10, "in_0"))
            .connect(pin(9, "audio"), pin(10, "in_1"))
            .output("audio", pin(10, "audio"));
        let program = definition
            .prepare(
                &acacia_audio_core::AudioMemory::default(),
                None,
                48_000,
                options(0),
                |_| Some(clip(&[0.1], 1)),
            )
            .unwrap();
        let (mut audio, mut mixer, rx) = engine();
        audio.play(&program, &PlayOptions::default()).unwrap();
        apply(&mut mixer, &rx);
        let mut output = [0.0; 4];
        render(&mut mixer, &mut output);
        let expected = (result + if a > b { result } else { 0.0 }) * 0.1;
        assert!(
            output.iter().all(|v| (*v - expected).abs() < 1e-6),
            "{operation:?}: {output:?}"
        );
    }
}
