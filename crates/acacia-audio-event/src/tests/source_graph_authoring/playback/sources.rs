//! The synth sources along the authored path: a document holding one compiles
//! to the node the programmatic API builds, and plays the same samples.

use acacia_audio_device::AudioState;
use acacia_audio_device::source_graph::SourceGraphDefinition;
use acacia_audio_device::source_graph::SourceGraphNodeKind as Kind;
use acacia_audio_mixer::source_graph::GraphSignal;
use acacia_audio_mixer::source_graph::GraphValue;
use acacia_audio_mixer::source_graph::authoring::AudioGraphSchema;
use acacia_graph::GraphListValue;

use super::*;
use acacia_audio_mixer::{
    source_graph::MAX_MODAL_MODES, source_graph::ModalMaterial, source_graph::ModalMode,
    source_graph::ModalOptions, source_graph::WindOptions,
};

fn descriptor_of(kind: &str) -> NodeKindDescriptor {
    AudioGraphSchema
        .schema()
        .nodes
        .into_iter()
        .find(|node| node.reference.key.as_str() == Keys::node(kind))
        .unwrap_or_else(|| panic!("the schema has no {kind} node"))
}

fn runtime_kinds(graph: &SourceGraphDefinition) -> Vec<&Kind> {
    graph.nodes.iter().map(|node| &node.kind).collect()
}

fn assert_declares(kind: &str, ports: &[&str], properties: &[&str]) {
    let descriptor = descriptor_of(kind);
    assert_eq!(descriptor.reference.key.as_str(), Keys::node(kind));
    for port in ports {
        assert!(
            descriptor
                .ports
                .iter()
                .any(|declared| declared.reference.key.as_str() == *port),
            "{kind} does not declare {port}"
        );
    }
    assert_eq!(descriptor.ports.len(), ports.len());
    for property in properties {
        assert!(
            descriptor
                .properties
                .iter()
                .any(|declared| declared.reference.key.as_str() == Keys::property(property)),
            "{kind} does not declare {property}"
        );
    }
    assert_eq!(descriptor.properties.len(), properties.len());
}

#[test]
fn wind_is_in_the_schema_with_its_pins_and_parameters() {
    assert_declares(
        "wind",
        &[
            "acacia.audio.port.wind.in.speed",
            "acacia.audio.port.wind.in.intensity",
            "acacia.audio.port.wind.out.audio",
        ],
        &[
            "options.seed",
            "options.speed",
            "options.intensity",
            "options.low_hz",
            "options.high_hz",
            "options.q",
            "options.turbulence",
        ],
    );
}

#[test]
fn a_wind_node_left_at_its_descriptor_defaults_is_the_runtime_default() {
    let mut doc = Document::new();
    let wind = doc.node("wind", &[]);
    let audio = doc.output("audio");
    doc.connect((wind, "audio"), (audio, Keys::OUTPUT_PIN));

    let definition = compiled(&doc.graph);

    assert_eq!(
        runtime_kinds(&definition),
        [&Kind::Wind {
            options: WindOptions::default()
        }]
    );
}

#[test]
fn authored_wind_plays_what_the_programmatic_node_plays() {
    let options = WindOptions {
        seed: 99,
        speed: 0.25,
        intensity: 0.5,
        low_hz: 150.0,
        high_hz: 5_000.0,
        q: 1.5,
        turbulence: 0.625,
    };
    let mut doc = Document::new();
    let speed = doc.input(
        "speed",
        Keys::SIGNAL_FLOAT,
        Keys::TYPE_FLOAT,
        Some(float(0.25)),
    );
    let intensity = doc.input(
        "intensity",
        Keys::SIGNAL_FLOAT,
        Keys::TYPE_FLOAT,
        Some(float(0.5)),
    );
    let wind = doc.node(
        "wind",
        &[
            ("options.seed", count(99)),
            ("options.speed", float(0.25)),
            ("options.intensity", float(0.5)),
            ("options.low_hz", float(150.0)),
            ("options.high_hz", float(5_000.0)),
            ("options.q", float(1.5)),
            ("options.turbulence", float(0.625)),
        ],
    );
    let audio = doc.output("audio");
    doc.connect((speed, "out"), (wind, "speed"));
    doc.connect((intensity, "out"), (wind, "intensity"));
    doc.connect((wind, "audio"), (audio, Keys::OUTPUT_PIN));
    let authored = compiled(&doc.graph);

    let value = |name: &str, value| Kind::Input {
        name: name.into(),
        signal: GraphSignal::Float,
        default: Some(GraphValue::Float(value)),
    };
    let mut programmatic = SourceGraphDefinition::default();
    programmatic
        .node(1, value("speed", 0.25))
        .node(2, value("intensity", 0.5))
        .node(3, Kind::Wind { options })
        .connect(pin(1, "out"), pin(3, "speed"))
        .connect(pin(2, "out"), pin(3, "intensity"))
        .output("audio", pin(3, "audio"));

    let control = |audio: &mut AudioState, voice| {
        audio
            .set_graph_value(voice, "speed", GraphValue::Float(1.0), 1_024)
            .unwrap();
    };
    let controlled = render(&authored, 4_800, control);
    assert_identical(&controlled, &render(&programmatic, 4_800, control));
    assert_ne!(
        controlled,
        render(&authored, 4_800, |_, _| {}),
        "the speed input changed nothing"
    );
}

#[test]
fn an_out_of_range_wind_option_is_reported_as_the_compiler_would() {
    let mut doc = Document::new();
    let wind = doc.node("wind", &[("options.speed", float(2.0))]);
    let audio = doc.output("audio");
    doc.connect((wind, "audio"), (audio, Keys::OUTPUT_PIN));

    let mut diagnostics = GraphDiagnostics::new();
    AudioGraphSchema.validate(&doc.graph, &mut diagnostics);

    assert!(has(&diagnostics, "audio.source_graph", "speed"));
}

#[test]
fn an_unknown_wind_property_is_refused() {
    let mut doc = Document::new();
    let wind = doc.node("wind", &[("options.gusts", float(2.0))]);
    let audio = doc.output("audio");
    doc.connect((wind, "audio"), (audio, Keys::OUTPUT_PIN));

    assert!(compile(&doc.graph).is_err());
}

#[test]
fn modal_is_in_the_schema_with_its_pins_and_parameters() {
    assert_declares(
        "modal",
        &[
            "acacia.audio.port.modal.in.strike",
            "acacia.audio.port.modal.in.velocity",
            "acacia.audio.port.modal.out.audio",
            "acacia.audio.port.modal.out.finished",
        ],
        &[
            "options.material",
            "options.fundamental_hz",
            "options.modes",
        ],
    );
    let descriptor = descriptor_of("modal");
    let material = descriptor
        .properties
        .iter()
        .find(|property| property.reference.key.as_str() == Keys::property("options.material"))
        .unwrap();
    let choices = material
        .choices
        .iter()
        .map(|choice| choice.value.key.as_str())
        .collect::<Vec<_>>();
    assert_eq!(choices, MATERIALS.map(|(key, _)| key));
}

const MATERIALS: [(&str, ModalMaterial); 4] = [
    ("acacia.audio.material.metal", ModalMaterial::Metal),
    ("acacia.audio.material.wood", ModalMaterial::Wood),
    ("acacia.audio.material.glass", ModalMaterial::Glass),
    ("acacia.audio.material.stone", ModalMaterial::Stone),
];

/// A modal node struck when the graph starts, holding these properties.
fn struck(properties: &[(&str, Authored)]) -> Document {
    let mut doc = Document::new();
    let start = doc.node("on_start", &[]);
    let modal = doc.node("modal", properties);
    let audio = doc.output("audio");
    doc.connect((start, "out"), (modal, "strike"));
    doc.connect((modal, "audio"), (audio, Keys::OUTPUT_PIN));
    doc
}

fn modal_options(definition: &SourceGraphDefinition) -> &ModalOptions {
    definition
        .nodes
        .iter()
        .find_map(|node| match &node.kind {
            Kind::Modal { options } => Some(options),
            _ => None,
        })
        .expect("the graph holds a modal node")
}

#[test]
fn a_modal_node_left_at_its_descriptor_defaults_is_the_runtime_default() {
    assert_eq!(
        modal_options(&compiled(&struck(&[]).graph)),
        &ModalOptions::default()
    );
}

#[test]
fn each_material_choice_lowers_to_its_preset() {
    for (key, material) in MATERIALS {
        let doc = struck(&[
            ("options.material", enum_value(key)),
            ("options.fundamental_hz", float(220.0)),
        ]);
        assert_eq!(
            modal_options(&compiled(&doc.graph)),
            &ModalOptions {
                material,
                fundamental_hz: 220.0,
                modes: Vec::new(),
            }
        );
    }
}

fn mode_table(mode: ModalMode) -> Authored {
    table(&[
        ("frequency", float(f64::from(mode.frequency))),
        ("decay", float(f64::from(mode.decay))),
        ("gain", float(f64::from(mode.gain))),
    ])
}

fn modes_list(values: Vec<Authored>) -> Authored {
    Authored::List(GraphListValue {
        element_type: descriptor(Keys::TYPE_MODES).unwrap(),
        values,
    })
}

#[test]
fn authored_modes_play_what_the_programmatic_bank_plays() {
    let modes = vec![
        ModalMode {
            frequency: 330.0,
            decay: 0.5,
            gain: 0.5,
        },
        ModalMode {
            frequency: 1_250.0,
            decay: 0.25,
            gain: 0.25,
        },
    ];
    let mut doc = Document::new();
    let strike = doc.input("strike", Keys::SIGNAL_TRIGGER, Keys::TYPE_TRIGGER, None);
    let velocity = doc.input(
        "velocity",
        Keys::SIGNAL_FLOAT,
        Keys::TYPE_FLOAT,
        Some(float(1.0)),
    );
    let modal = doc.node(
        "modal",
        &[(
            "options.modes",
            modes_list(modes.iter().copied().map(mode_table).collect()),
        )],
    );
    let audio = doc.output("audio");
    doc.connect((strike, "out"), (modal, "strike"));
    doc.connect((velocity, "out"), (modal, "velocity"));
    doc.connect((modal, "audio"), (audio, Keys::OUTPUT_PIN));
    let authored = compiled(&doc.graph);

    let mut programmatic = SourceGraphDefinition::default();
    programmatic
        .node(
            1,
            Kind::Input {
                name: "strike".into(),
                signal: GraphSignal::Trigger,
                default: None,
            },
        )
        .node(
            2,
            Kind::Input {
                name: "velocity".into(),
                signal: GraphSignal::Float,
                default: Some(GraphValue::Float(1.0)),
            },
        )
        .node(
            3,
            Kind::Modal {
                options: ModalOptions {
                    modes,
                    ..Default::default()
                },
            },
        )
        .connect(pin(1, "out"), pin(3, "strike"))
        .connect(pin(2, "out"), pin(3, "velocity"))
        .output("audio", pin(3, "audio"));

    let control = |audio: &mut AudioState, voice| {
        audio
            .set_graph_value(voice, "velocity", GraphValue::Float(0.5), 100)
            .unwrap();
        audio.trigger_graph(voice, "strike", 100).unwrap();
        audio.trigger_graph(voice, "strike", 2_411).unwrap();
    };
    assert_identical(
        &render(&authored, 4_800, control),
        &render(&programmatic, 4_800, control),
    );
}

#[test]
fn modal_options_out_of_range_are_reported_as_the_compiler_would() {
    let mode = |frequency| {
        mode_table(ModalMode {
            frequency,
            decay: 1.0,
            gain: 1.0,
        })
    };
    let too_many = (0..=MAX_MODAL_MODES).map(|_| mode(440.0)).collect();
    for (properties, named) in [
        (
            vec![("options.fundamental_hz", float(-1.0))],
            "fundamental_hz",
        ),
        (
            vec![("options.modes", modes_list(vec![mode(-1.0)]))],
            "modes",
        ),
        (vec![("options.modes", modes_list(too_many))], "modes"),
    ] {
        let mut diagnostics = GraphDiagnostics::new();
        AudioGraphSchema.validate(&struck(&properties).graph, &mut diagnostics);
        assert!(has(&diagnostics, "audio.source_graph", named), "{named}");
    }
}

#[test]
fn a_bad_modal_document_is_refused() {
    let extra = table(&[
        ("frequency", float(440.0)),
        ("decay", float(1.0)),
        ("gain", float(1.0)),
        ("q", float(1.0)),
    ]);
    let doc = struck(&[("options.modes", modes_list(vec![extra]))]);
    assert!(compile(&doc.graph).is_err(), "a mode's unknown field");

    let doc = struck(&[("options.hardness", float(1.0))]);
    assert!(compile(&doc.graph).is_err(), "an unknown property");

    let mut doc = Document::new();
    let modal = doc.node("modal", &[]);
    let audio = doc.output("audio");
    doc.connect((modal, "audio"), (audio, Keys::OUTPUT_PIN));
    assert!(compile(&doc.graph).is_err(), "nothing to strike it");
}
