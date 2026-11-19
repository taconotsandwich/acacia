//! Every compile error points at the authored element an author has to fix.

use acacia_graph::{GraphDiagnostic, GraphElementId, GraphValue, PortCapacity, VariableId};

use crate::graph::authoring::AnimationGraphDescriptorKeys as Keys;
use crate::graph::descriptor::{DescriptorCompileError, ParameterKind};

use super::super::compiler::descriptor_failure;
use super::super::lower::lower;
use super::builders::*;
use super::catalogue::{KindGraph, kind};
use super::nodes_basic::{asset, play_clip};

#[test]
fn repeated_parameter_name_points_at_the_later_variable() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    builder.variable("speed", Keys::TYPE_FLOAT, Some(GraphValue::F64(1.0)));
    let repeated = builder.variable("speed", Keys::TYPE_FLOAT, Some(GraphValue::F64(2.0)));
    let play = play_clip(&mut builder, asset("clip"), None);
    builder.output(&play);

    let diagnostic = error(&builder, "animation3d.duplicate_parameter_name");
    assert_eq!(diagnostic.element, Some(GraphElementId::Variable(repeated)));
}

#[test]
fn blank_parameter_name_points_at_its_variable() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    builder.variable("speed", Keys::TYPE_FLOAT, Some(GraphValue::F64(1.0)));
    let blank = builder.variable("  ", Keys::TYPE_FLOAT, Some(GraphValue::F64(2.0)));
    let play = play_clip(&mut builder, asset("clip"), None);
    builder.output(&play);

    let diagnostic = error(&builder, "animation3d.duplicate_parameter_name");
    assert_eq!(diagnostic.element, Some(GraphElementId::Variable(blank)));
}

#[test]
fn parameter_of_the_wrong_kind_points_at_its_variable() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let choice = builder.variable("choice", Keys::TYPE_FLOAT, Some(GraphValue::F64(0.0)));
    let play = play_clip(&mut builder, asset("clip"), None);
    let select = builder.node(
        Keys::NODE_SELECT,
        Some(Keys::PORT_SELECT_POSE),
        &[(Keys::PORT_SELECT_BRANCHES, PortCapacity::Multi)],
        props([(Keys::PROPERTY_CONDITION_PARAM, variable_value(choice))]),
    );
    builder.connect(&play, &select, Keys::PORT_SELECT_BRANCHES, Some(0));
    builder.output(&select);

    let diagnostic = error(&builder, "animation3d.parameter_kind_mismatch");
    assert_eq!(diagnostic.element, Some(GraphElementId::Variable(choice)));
}

#[test]
fn motion_match_steering_errors_point_at_their_property() {
    for key in [
        Keys::PROPERTY_DESIRED_VELOCITY_PARAM,
        Keys::PROPERTY_DESIRED_FACING_PARAM,
        Keys::PROPERTY_STEERING_HALF_LIFE,
    ] {
        let mut builder = GraphBuilder::new(asset("skeleton"));
        let speed = builder.variable("speed", Keys::TYPE_FLOAT, Some(GraphValue::F64(1.0)));
        // A Float variable where a Vec3 one belongs; a half-life of zero.
        let value = if key == Keys::PROPERTY_STEERING_HALF_LIFE {
            GraphValue::F64(0.0)
        } else {
            variable_value(speed)
        };
        let node = builder.node(
            Keys::NODE_MOTION_MATCH,
            Some(Keys::PORT_MOTION_MATCH_POSE),
            &[],
            props([
                (Keys::PROPERTY_DATABASE, asset_value(asset("database"))),
                (key, value),
            ]),
        );
        builder.output(&node);

        let diagnostic = error(&builder, "animation3d.property_invalid");
        assert_eq!(
            diagnostic.element,
            Some(GraphElementId::Node(node.id)),
            "{key}"
        );
        assert_eq!(diagnostic.property, Some(reference(key)), "{key}");
    }
}

#[test]
fn blank_slot_name_points_at_the_first_montage_slot_using_it() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let play = play_clip(&mut builder, asset("clip"), None);
    let first = montage_slot(&mut builder, "  ", &play);
    let second = montage_slot(&mut builder, "  ", &first);
    builder.output(&second);

    let diagnostic = error(&builder, "animation3d.duplicate_slot_name");
    assert_eq!(diagnostic.element, Some(GraphElementId::Node(first.id)));
    assert_eq!(
        diagnostic.property,
        Some(reference(Keys::PROPERTY_SLOT_NAME))
    );
}

#[test]
fn runtime_errors_point_at_the_elements_they_name() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let speed = builder.variable("speed", Keys::TYPE_FLOAT, Some(GraphValue::F64(1.0)));
    let play = play_clip(&mut builder, asset("clip"), Some(speed));
    let slot = montage_slot(&mut builder, "Upper", &play);
    builder.output(&slot);
    let lowered = lower(&builder.graph).expect("lower graph");
    let locate = |error: DescriptorCompileError| {
        let diagnostic = descriptor_failure(error, &lowered)
            .diagnostics
            .into_vec()
            .remove(0);
        (diagnostic.element, diagnostic.property)
    };
    let node = |id| (Some(GraphElementId::Node(id)), None);
    let variable = (Some(GraphElementId::Variable(speed)), None);
    let slot_name = (
        Some(GraphElementId::Node(slot.id)),
        Some(reference(Keys::PROPERTY_SLOT_NAME)),
    );

    assert_eq!(
        locate(DescriptorCompileError::InvalidNodeInput {
            node: 1,
            reason: "bad".to_string(),
        }),
        node(play.id)
    );
    assert_eq!(
        locate(DescriptorCompileError::InvalidState {
            node: 2,
            state: "Idle".to_string(),
        }),
        node(slot.id)
    );
    assert_eq!(
        locate(DescriptorCompileError::DuplicateNodeId(1)),
        node(play.id)
    );
    assert_eq!(
        locate(DescriptorCompileError::UnknownNodeId(2)),
        node(slot.id)
    );
    assert_eq!(
        locate(DescriptorCompileError::DuplicateParameterId(1)),
        variable
    );
    assert_eq!(
        locate(DescriptorCompileError::UnknownParameterId(1)),
        variable
    );
    assert_eq!(
        locate(DescriptorCompileError::ParameterKindMismatch {
            id: 1,
            expected: ParameterKind::Int,
            actual: ParameterKind::Float,
        }),
        variable
    );
    assert_eq!(
        locate(DescriptorCompileError::DuplicateSlotId(1)),
        slot_name
    );
    assert_eq!(locate(DescriptorCompileError::UnknownSlotId(1)), slot_name);
    assert_eq!(
        locate(DescriptorCompileError::DuplicateSlotName("  ".to_string())),
        (None, None)
    );
    assert_eq!(
        locate(DescriptorCompileError::UnknownParameterId(9)),
        (None, None)
    );
    assert_eq!(locate(DescriptorCompileError::CycleDetected), (None, None));
    assert_eq!(locate(DescriptorCompileError::EmptyOutput), (None, None));
}

#[test]
fn unknown_variable_reference_names_the_property() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let play = play_clip(&mut builder, asset("clip"), Some(VariableId::new()));
    builder.output(&play);

    error(&builder, "graph.missing_variable_reference");
    let failure = lower(&builder.graph)
        .err()
        .expect("lowering rejects the dangling variable reference");
    let diagnostic = &failure.diagnostics.as_slice()[0];
    assert_eq!(diagnostic.code, "animation3d.parameter_missing");
    assert_eq!(diagnostic.element, Some(GraphElementId::Node(play.id)));
    assert_eq!(
        diagnostic.property,
        Some(reference(Keys::PROPERTY_SPEED_PARAM))
    );
}

#[test]
fn nested_value_errors_name_the_enclosing_property() {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let blend = builder.variable("blend", Keys::TYPE_FLOAT, Some(GraphValue::F64(0.0)));
    let space = builder.node(
        Keys::NODE_BLEND_SPACE_1D,
        Some(Keys::PORT_BLEND_SPACE_1D_POSE),
        &[],
        props([
            (Keys::PROPERTY_PARAM, variable_value(blend)),
            (
                Keys::PROPERTY_ENTRIES,
                list(vec![map([("position", GraphValue::F64(0.0))])]),
            ),
        ]),
    );
    builder.output(&space);

    let diagnostic = error(&builder, "animation3d.property_invalid");
    assert_eq!(diagnostic.element, Some(GraphElementId::Node(space.id)));
    assert_eq!(diagnostic.property, Some(reference(Keys::PROPERTY_ENTRIES)));
}

#[test]
fn chain_ik_pole_of_the_wrong_kind_points_at_its_property() {
    let mut graph = KindGraph::complete(&kind(Keys::NODE_IK_CHAIN));
    let node = graph.node;
    let pole = graph
        .builder
        .variable("pole", Keys::TYPE_FLOAT, Some(GraphValue::F64(1.0)));
    graph
        .builder
        .node_mut(node)
        .properties
        .insert(key(Keys::PROPERTY_POLE_PARAM), variable_value(pole));

    let diagnostic = error(&graph.builder, "animation3d.property_invalid");
    assert_eq!(diagnostic.element, Some(GraphElementId::Node(node)));
    assert_eq!(
        diagnostic.property,
        Some(reference(Keys::PROPERTY_POLE_PARAM))
    );
    assert!(
        diagnostic.message.contains("expected a Vec3 variable"),
        "{}",
        diagnostic.message
    );
}

#[test]
fn edges_must_be_pose_edges_between_ports() {
    let blend = kind(Keys::NODE_BLEND);

    let mut graph = KindGraph::complete(&blend);
    let edge = &mut graph.builder.graph.edges[0];
    edge.kind = reference("acacia.animation3d.edge.other");
    let edge_id = edge.id;
    let diagnostic = error(&graph.builder, "animation3d.edge_kind");
    assert_eq!(diagnostic.element, Some(GraphElementId::Edge(edge_id)));

    let mut graph = KindGraph::complete(&blend);
    let edge = &mut graph.builder.graph.edges[0];
    edge.properties.insert(
        key("acacia.animation3d.property.weight"),
        GraphValue::F64(1.0),
    );
    let edge_id = edge.id;
    let diagnostic = error(&graph.builder, "animation3d.edge_property");
    assert_eq!(diagnostic.element, Some(GraphElementId::Edge(edge_id)));
    assert_eq!(
        diagnostic.property,
        Some(reference("acacia.animation3d.property.weight"))
    );

    let mut graph = KindGraph::complete(&blend);
    let edge = &mut graph.builder.graph.edges[0];
    edge.from.port = None;
    edge.to.port = None;
    let edge_id = edge.id;
    let diagnostic = error(&graph.builder, "animation3d.edge_endpoint");
    assert_eq!(diagnostic.element, Some(GraphElementId::Edge(edge_id)));
}

#[test]
fn nodes_must_match_their_catalogued_version_and_placement() {
    let blend = kind(Keys::NODE_BLEND);

    let mut graph = KindGraph::complete(&blend);
    let node = graph.node;
    graph.builder.node_mut(node).kind_version = 2;
    let diagnostic = error(&graph.builder, "animation3d.node_version");
    assert_eq!(diagnostic.element, Some(GraphElementId::Node(node)));
    assert!(
        diagnostic
            .message
            .contains("unsupported version 2; expected 1")
    );

    let mut graph = KindGraph::complete(&blend);
    let node = graph.node;
    let parent = graph.builder.graph.nodes[1].id;
    graph.builder.node_mut(node).parent = Some(parent);
    let diagnostic = error(&graph.builder, "animation3d.node_parent");
    assert_eq!(diagnostic.element, Some(GraphElementId::Node(node)));
}

fn montage_slot(builder: &mut GraphBuilder, name: &str, source: &NodeHandle) -> NodeHandle {
    let slot = builder.node(
        Keys::NODE_MONTAGE_SLOT,
        Some(Keys::PORT_MONTAGE_SLOT_POSE),
        &[(Keys::PORT_MONTAGE_SLOT_SOURCE, PortCapacity::Single)],
        props([(
            Keys::PROPERTY_SLOT_NAME,
            GraphValue::String(name.to_string()),
        )]),
    );
    builder.connect(source, &slot, Keys::PORT_MONTAGE_SLOT_SOURCE, None);
    slot
}

fn error(builder: &GraphBuilder, code: &str) -> GraphDiagnostic {
    let failure = compile(&builder.graph).expect_err("graph should fail compilation");
    let found = failure
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == code)
        .cloned();
    found.unwrap_or_else(|| panic!("missing {code}: {:?}", failure.diagnostics.as_slice()))
}
