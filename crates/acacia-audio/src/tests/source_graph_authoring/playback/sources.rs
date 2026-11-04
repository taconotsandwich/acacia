//! The synth sources along the authored path: a document holding one compiles
//! to the node the programmatic API builds, and plays the same samples.

use super::*;
use crate::source_graph::WindOptions;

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
