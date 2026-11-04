use acacia_graph::{GraphValue, PortCapacity};

use crate::graph::authoring::AnimationGraphDescriptorKeys as Keys;

use super::builders::*;
use super::nodes_basic::{asset, play_clip};

#[test]
fn wrong_domain_reports_domain_mismatch() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    builder.graph.domain = reference("acacia.shader");
    assert_code(&builder, "animation3d.domain_mismatch");
}

#[test]
fn wrong_domain_version_reports_domain_version() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    builder.graph.domain_version = u32::MAX;
    assert_code(&builder, "animation3d.domain_version");
}

#[test]
fn a_skeleton_that_is_not_an_asset_reports_skeleton_invalid() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    builder
        .graph
        .settings
        .insert(key(Keys::PROPERTY_SKELETON), GraphValue::Bool(true));
    assert_code(&builder, "animation3d.skeleton_invalid");
}

#[test]
fn unknown_node_kind_reports_node_unsupported() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let unknown = builder.node(
        "acacia.animation3d.node.unknown",
        Some("acacia.animation3d.port.unknown.pose"),
        &[],
        props([]),
    );
    builder.output(&unknown);
    assert_code(&builder, "animation3d.node_unsupported");
}

#[test]
fn the_removed_state_machine_kind_reports_node_unsupported() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let machine = builder.node(
        "acacia.animation3d.node.state_machine",
        Some("acacia.animation3d.port.state_machine.pose"),
        &[],
        props([]),
    );
    builder.output(&machine);
    assert_code(&builder, "animation3d.node_unsupported");
}

#[test]
fn transitions_on_a_playback_channel_report_property_unknown() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let channel = builder.node(
        Keys::NODE_PLAYBACK_CHANNEL,
        Some(Keys::PORT_PLAYBACK_CHANNEL_POSE),
        &[(Keys::PORT_PLAYBACK_CHANNEL_STATES_POSE, PortCapacity::Multi)],
        props([("acacia.animation3d.property.transitions", list(Vec::new()))]),
    );
    builder.output(&channel);
    assert_code(&builder, "animation3d.property_unknown");
}

#[test]
fn unknown_variable_type_reports_variable_type() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    builder.variable(
        "bad",
        "acacia.animation3d.type.unknown",
        Some(GraphValue::F64(0.0)),
    );
    assert_code(&builder, "animation3d.variable_type");
}

#[test]
fn zero_output_nodes_reports_output_missing() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    play_clip(&mut builder, asset("clip"), None);
    assert_code(&builder, "animation3d.output_missing");
}

#[test]
fn two_output_nodes_reports_output_multiple() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let play = play_clip(&mut builder, asset("clip"), None);
    builder.output(&play);
    builder.output(&play);
    assert_code(&builder, "animation3d.output_multiple");
}

#[test]
fn cycle_reports_cycle() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let alpha = builder.variable("alpha", Keys::TYPE_FLOAT, Some(GraphValue::F64(0.5)));
    let play = play_clip(&mut builder, asset("clip"), None);
    let a = blend_node(&mut builder, alpha);
    let b = blend_node(&mut builder, alpha);
    builder.connect(&b, &a, Keys::PORT_BLEND_A, None);
    builder.connect(&play, &a, Keys::PORT_BLEND_B, None);
    builder.connect(&a, &b, Keys::PORT_BLEND_A, None);
    builder.connect(&play, &b, Keys::PORT_BLEND_B, None);
    builder.output(&b);
    assert_code(&builder, "animation3d.cycle");
}

fn blend_node(builder: &mut GraphBuilder, alpha: acacia_graph::VariableId) -> NodeHandle {
    builder.node(
        Keys::NODE_BLEND,
        Some(Keys::PORT_BLEND_POSE),
        &[
            (Keys::PORT_BLEND_A, PortCapacity::Single),
            (Keys::PORT_BLEND_B, PortCapacity::Single),
        ],
        props([(Keys::PROPERTY_ALPHA_PARAM, variable_value(alpha))]),
    )
}

fn assert_code(builder: &GraphBuilder, expected: &str) {
    let failure = compile(&builder.graph).expect_err("graph should fail compilation");
    assert!(
        failure
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == expected),
        "missing diagnostic {expected}: {:?}",
        failure.diagnostics.as_slice()
    );
}
