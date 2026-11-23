//! The domain's descriptors against the runtime they describe.

use super::*;
use acacia_audio_mixer::source_graph::GraphNodePin;
use acacia_audio_mixer::source_graph::GraphSignal;
use acacia_audio_mixer::source_graph::authoring::AudioGraphSchema;
use acacia_audio_mixer::source_graph::authoring::lower::lower_node;
use acacia_graph::{GraphDocument as Doc, PortFlags};

/// A node of every kind, connected to nothing, on a graph that is otherwise
/// valid.
fn with_node(kind: &str) -> (Doc, usize) {
    let mut doc = Document::new();
    let properties: Vec<(&str, Authored)> = match kind {
        "clip" | "granular" => vec![("clip", asset(clip_id()))],
        _ => Vec::new(),
    };
    let node = doc.node(kind, &properties);
    (doc.graph, node)
}

fn data_type(signal: GraphSignal) -> &'static str {
    match signal {
        GraphSignal::Audio { .. } => Keys::TYPE_AUDIO,
        GraphSignal::Float => Keys::TYPE_FLOAT,
        GraphSignal::Integer => Keys::TYPE_INTEGER,
        GraphSignal::Boolean => Keys::TYPE_BOOLEAN,
        GraphSignal::Trigger => Keys::TYPE_TRIGGER,
    }
}

fn assert_port(descriptor: &acacia_graph::PortDescriptor, pin: &GraphNodePin) {
    assert_eq!(
        descriptor.data_type.key.as_str(),
        data_type(pin.signal),
        "{} carries the wrong type",
        descriptor.reference.key
    );
    assert_eq!(
        descriptor.direction == PortDirection::Input && !pin.required,
        descriptor.flags.contains(PortFlags::OPTIONAL),
        "{} disagrees about being required",
        descriptor.reference.key
    );
}

#[test]
fn the_schema_is_valid() {
    AudioGraphSchema.schema().validate().unwrap();
}

#[test]
fn every_runtime_node_has_a_descriptor() {
    let schema = AudioGraphSchema.schema();
    let kinds = schema
        .nodes
        .iter()
        .map(|node| node.reference.key.as_str().to_string())
        .collect::<Vec<_>>();
    for kind in [
        "input",
        "constant",
        "oscillator",
        "clip",
        "granular",
        "effect",
        "gain",
        "mix",
        "math",
        "greater",
        "select",
        "delay",
        "on_start",
        "interval",
        "trigger_merge",
        "trigger_gate",
        "sample_hold",
        "wind",
        "modal",
    ] {
        assert!(
            kinds.contains(&Keys::node(kind)),
            "{kind} has no descriptor"
        );
    }
    assert_eq!(kinds.len(), 20);
}

#[test]
fn descriptor_ports_are_the_runtime_pins_of_a_default_node() {
    let schema = AudioGraphSchema.schema();
    let mut checked = 0;
    for descriptor in &schema.nodes {
        let kind = descriptor
            .reference
            .key
            .as_str()
            .strip_prefix(Keys::NODE_PREFIX)
            .unwrap();
        if kind == Keys::OUTPUT_KIND {
            continue;
        }
        let (graph, index) = with_node(kind);
        let target = GraphTargetProfile::default();
        let mut resolver = Accept;
        let mut context = GraphCompileContext::new(&target, &mut resolver);
        // The node alone is enough to read its pins, whatever else the graph
        // lacks, so the runtime kind comes from lowering it.
        let runtime = lower_node(&graph.nodes[index], kind, &mut context).unwrap();
        let inputs = runtime.input_pins(None).unwrap();
        let outputs = runtime.output_pins();
        for port in &descriptor.ports {
            let pin_name = port
                .reference
                .key
                .as_str()
                .strip_prefix(&Keys::port_prefix(kind, port.direction))
                .unwrap();
            let pins = match port.direction {
                PortDirection::Input => &inputs,
                PortDirection::Output => &outputs,
            };
            let pin = pins
                .iter()
                .find(|pin| pin.name == pin_name)
                .unwrap_or_else(|| panic!("{kind} has no pin '{pin_name}'"));
            assert_port(port, pin);
            checked += 1;
        }
        for pin in inputs.iter().chain(&outputs) {
            if pin.name.starts_with("param_") {
                continue;
            }
            assert!(
                descriptor.ports.iter().any(|port| {
                    port.reference
                        .key
                        .as_str()
                        .ends_with(&format!(".{}", pin.name))
                }),
                "{kind} has no port for pin '{}'",
                pin.name
            );
        }
    }
    assert!(checked > 40, "only {checked} ports were compared");
}

#[test]
fn the_template_compiles_to_a_playable_graph() {
    let schema = AudioGraphSchema.schema();
    let template = schema.templates[0].instantiate("Tone");

    let mut diagnostics = GraphDiagnostics::new();
    AudioGraphSchema.validate(&template, &mut diagnostics);

    assert!(!diagnostics.has_errors());
    let definition = compiled(&template);
    let layout = definition.structure_layout().unwrap();
    assert_eq!(layout.outputs[0].name, "audio");
}

#[test]
fn validation_reports_what_the_compiler_would() {
    let mut doc = Document::new();
    let tone = doc.node("oscillator", &[("options.frequency", float(-1.0))]);
    let audio = doc.output("audio");
    doc.connect((tone, "audio"), (audio, Keys::OUTPUT_PIN));

    let mut diagnostics = GraphDiagnostics::new();
    AudioGraphSchema.validate(&doc.graph, &mut diagnostics);

    assert!(has(&diagnostics, "audio.source_graph", "frequency"));
}

#[test]
fn compilation_is_deterministic() {
    let graph = authored_tour(clip_id());

    assert_eq!(
        compile(&graph).unwrap().bytes,
        compile(&graph).unwrap().bytes
    );
}
