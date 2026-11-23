//! What the compiler refuses, each on the element at fault. Audio rules come
//! from the runtime's own validation, so the runtime's messages reach authors.

use super::*;
use acacia_audio_mixer::{
    source_graph::MAX_GRAPH_CONNECTIONS, source_graph::MAX_GRAPH_DELAY_SAMPLES,
    source_graph::MAX_GRAPH_NODES,
};

fn delay_of_audio(doc: &mut Document, frames: u64) -> usize {
    let delay = doc.node(
        "delay",
        &[
            ("signal", signal_value(Keys::SIGNAL_AUDIO)),
            ("channels", count(1)),
            ("frames", count(frames)),
        ],
    );
    doc.retype(delay, "in", Keys::TYPE_AUDIO);
    doc.retype(delay, "out", Keys::TYPE_AUDIO);
    delay
}

/// A tone reaching the graph's output.
fn tone_to_output(doc: &mut Document) {
    let tone = doc.node("oscillator", &[]);
    let audio = doc.output("audio");
    doc.connect((tone, "audio"), (audio, Keys::OUTPUT_PIN));
}

#[test]
fn a_cycle_without_a_delay_is_refused_on_a_node_in_it() {
    let mut doc = Document::new();
    let tone = doc.node("oscillator", &[]);
    let mix = doc.node("mix", &[("channels", count(1)), ("inputs", count(2))]);
    let loop_gain = doc.node("gain", &[("channels", count(1)), ("gain", float(0.5))]);
    let audio = doc.output("audio");
    doc.connect((tone, "audio"), (mix, "in_0"));
    doc.connect((loop_gain, "audio"), (mix, "in_1"));
    doc.connect((mix, "audio"), (loop_gain, "audio"));
    doc.connect((mix, "audio"), (audio, Keys::OUTPUT_PIN));

    let diagnostics = diagnostics_of(compile(&doc.graph));

    let found = diagnostics
        .iter()
        .find(|diagnostic| diagnostic.message.contains("zero-delay cycle"))
        .expect("a zero-delay cycle diagnostic");
    assert_eq!(found.code, "audio.source_graph");
    let looped = [doc.graph.nodes[mix].id, doc.graph.nodes[loop_gain].id];
    assert!(matches!(
        found.element,
        Some(GraphElementId::Node(node)) if looped.contains(&node)
    ));
}

#[test]
fn a_cycle_that_a_delay_breaks_is_accepted() {
    let mut doc = Document::new();
    let tone = doc.node("oscillator", &[]);
    let mix = doc.node("mix", &[("channels", count(1)), ("inputs", count(2))]);
    let echo = delay_of_audio(&mut doc, 1);
    let audio = doc.output("audio");
    doc.connect((tone, "audio"), (mix, "in_0"));
    doc.connect((echo, "out"), (mix, "in_1"));
    doc.connect((mix, "audio"), (echo, "in"));
    doc.connect((mix, "audio"), (audio, Keys::OUTPUT_PIN));

    assert_eq!(
        compiled(&doc.graph)
            .structure_layout()
            .unwrap()
            .delay_samples,
        1
    );
}

#[test]
fn a_channel_mismatch_is_refused() {
    let mut doc = Document::new();
    let tone = doc.node("oscillator", &[]);
    let stereo = doc.node("gain", &[("channels", count(2)), ("gain", float(1.0))]);
    let audio = doc.output("audio");
    doc.connect((tone, "audio"), (stereo, "audio"));
    doc.connect((stereo, "audio"), (audio, Keys::OUTPUT_PIN));

    let diagnostics = diagnostics_of(compile(&doc.graph));

    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "audio.source_graph")
    );
}

#[test]
fn the_node_limit_is_the_runtimes() {
    let mut doc = Document::new();
    tone_to_output(&mut doc);
    for _ in 0..MAX_GRAPH_NODES {
        doc.node("constant", &[("value", float(0.0))]);
    }

    assert!(has(
        &diagnostics_of(compile(&doc.graph)),
        "audio.source_graph",
        "512"
    ));
}

#[test]
fn the_connection_limit_is_the_runtimes() {
    let mut doc = Document::new();
    let start = doc.node("on_start", &[]);
    let merge = doc.node(
        "trigger_merge",
        &[("inputs", count(MAX_GRAPH_CONNECTIONS as u64 + 1))],
    );
    for input in 2..=MAX_GRAPH_CONNECTIONS {
        doc.dynamic_port(merge, &format!("in_{input}"), Keys::TYPE_TRIGGER);
    }
    for input in 0..=MAX_GRAPH_CONNECTIONS {
        doc.connect((start, "out"), (merge, &format!("in_{input}")));
    }
    tone_to_output(&mut doc);

    assert!(
        diagnostics_of(compile(&doc.graph))
            .iter()
            .any(|diagnostic| diagnostic.code == "audio.source_graph")
    );
}

#[test]
fn the_delay_limit_is_the_runtimes() {
    let mut doc = Document::new();
    let tone = doc.node("oscillator", &[]);
    let echo = delay_of_audio(&mut doc, MAX_GRAPH_DELAY_SAMPLES as u64 + 1);
    let audio = doc.output("audio");
    doc.connect((tone, "audio"), (echo, "in"));
    doc.connect((echo, "out"), (audio, Keys::OUTPUT_PIN));

    assert!(
        diagnostics_of(compile(&doc.graph))
            .iter()
            .any(|diagnostic| diagnostic.code == "audio.source_graph")
    );
}

#[test]
fn a_port_that_lies_about_its_type_is_refused_even_unconnected() {
    let mut doc = Document::new();
    tone_to_output(&mut doc);
    let gain = doc.node("gain", &[("channels", count(1)), ("gain", float(1.0))]);
    doc.retype(gain, "gain", Keys::TYPE_BOOLEAN);

    assert!(
        diagnostics_of(compile(&doc.graph))
            .iter()
            .any(|diagnostic| diagnostic.code == "audio.source_graph"
                || diagnostic.code == "audio.port_type")
    );
}

#[test]
fn an_edge_between_different_port_types_is_refused_on_the_edge() {
    let mut doc = Document::new();
    let start = doc.node("on_start", &[]);
    let tone = doc.node("oscillator", &[]);
    let audio = doc.output("audio");
    doc.connect((tone, "audio"), (audio, Keys::OUTPUT_PIN));
    let edge = doc.connect((start, "out"), (tone, "frequency"));

    let diagnostics = diagnostics_of(compile(&doc.graph));

    let found = diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "audio.port_type")
        .expect("an audio.port_type diagnostic");
    assert_eq!(found.element, Some(GraphElementId::Edge(edge)));
}

#[test]
fn an_edge_of_the_wrong_kind_is_refused() {
    let mut doc = Document::new();
    tone_to_output(&mut doc);
    doc.graph.edges[0].kind = descriptor(Keys::EDGE_VALUE).unwrap();

    assert!(has(
        &diagnostics_of(compile(&doc.graph)),
        "audio.edge_kind",
        "cannot join"
    ));
}

#[test]
fn an_output_needs_exactly_one_source() {
    let mut doc = Document::new();
    tone_to_output(&mut doc);
    doc.output("unfed");

    assert!(has(
        &diagnostics_of(compile(&doc.graph)),
        "audio.output_source",
        "'unfed'"
    ));
}

#[test]
fn variables_are_not_part_of_the_domain() {
    let mut doc = Document::new();
    tone_to_output(&mut doc);
    doc.graph.variables.push(acacia_graph::GraphVariable {
        id: acacia_graph::VariableId::new(),
        name: "speed".to_string(),
        data_type: descriptor(Keys::TYPE_FLOAT).unwrap(),
        scope: acacia_graph::VariableScope::Local,
        default_value: None,
        order: 0,
        extensions: Default::default(),
    });

    assert!(has(
        &diagnostics_of(compile(&doc.graph)),
        "audio.variables",
        "input nodes"
    ));
}

#[test]
fn another_domain_or_version_is_refused() {
    let mut doc = Document::new();
    tone_to_output(&mut doc);
    let mut newer = doc.graph.clone();
    newer.domain_version = 2;
    assert!(has(
        &diagnostics_of(compile(&newer)),
        "audio.domain_version",
        "found 2"
    ));

    let mut other = doc.graph;
    other.domain = descriptor("acacia.shader").unwrap();
    assert!(has(
        &diagnostics_of(compile(&other)),
        "audio.domain_mismatch",
        "acacia.shader"
    ));
}

#[test]
fn a_node_of_no_kind_and_a_property_of_no_field_name_themselves() {
    let mut doc = Document::new();
    tone_to_output(&mut doc);
    let stray = doc.node("on_start", &[]);
    doc.graph.nodes[stray].kind = descriptor("acacia.shader.node.add").unwrap();
    assert!(has(
        &diagnostics_of(compile(&doc.graph)),
        "audio.node_kind",
        "acacia.shader.node.add"
    ));

    let mut doc = Document::new();
    tone_to_output(&mut doc);
    doc.node("on_start", &[("bogus", float(1.0))]);
    assert!(has(
        &diagnostics_of(compile(&doc.graph)),
        "audio.node_properties",
        "on_start"
    ));
}

#[test]
fn a_value_the_runtime_refuses_keeps_its_message() {
    let mut doc = Document::new();
    let tone = doc.node("oscillator", &[("options.frequency", float(-1.0))]);
    let audio = doc.output("audio");
    doc.connect((tone, "audio"), (audio, Keys::OUTPUT_PIN));

    assert!(has(
        &diagnostics_of(compile(&doc.graph)),
        "audio.source_graph",
        "frequency"
    ));
}
