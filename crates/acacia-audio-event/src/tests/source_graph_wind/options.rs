use acacia_audio_core::AudioError;
use acacia_audio_device::source_graph::SourceGraphDefinition;
use acacia_audio_device::source_graph::SourceGraphNodeKind;
use acacia_audio_mixer::source_graph::GraphSignal;
use acacia_audio_mixer::source_graph::SourceGraphOptions;

use super::*;

#[test]
fn options_out_of_range_are_refused_and_the_pins_are_the_documented_ones() {
    let defaults = WindOptions::default();
    let cases = [
        WindOptions {
            speed: 1.5,
            ..defaults
        },
        WindOptions {
            intensity: f32::NAN,
            ..defaults
        },
        WindOptions {
            low_hz: 0.0,
            ..defaults
        },
        WindOptions {
            high_hz: 100.0,
            ..defaults
        },
        WindOptions { q: 0.0, ..defaults },
        WindOptions {
            turbulence: -1.0,
            ..defaults
        },
    ];
    for options in cases {
        let mut graph = SourceGraphDefinition::default();
        graph
            .node(1, SourceGraphNodeKind::Wind { options })
            .output("audio", pin(1, "audio"));
        assert!(
            matches!(
                graph.prepare(
                    &AudioMemory::default(),
                    None,
                    SAMPLE_RATE,
                    SourceGraphOptions::default(),
                    |_| None,
                ),
                Err(AudioError::InvalidGraph(_))
            ),
            "{options:?} was accepted"
        );
    }
    let kind = SourceGraphNodeKind::Wind {
        options: WindOptions::default(),
    };
    let names = |pins: Vec<acacia_audio_mixer::source_graph::GraphNodePin>| {
        pins.into_iter()
            .map(|pin| (pin.name, pin.signal, pin.required))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(kind.input_pins(None).unwrap()),
        [
            ("speed".to_string(), GraphSignal::Float, false),
            ("intensity".to_string(), GraphSignal::Float, false),
        ]
    );
    assert_eq!(
        names(kind.output_pins()),
        [(
            "audio".to_string(),
            GraphSignal::Audio { channels: 1 },
            false
        )]
    );
}
