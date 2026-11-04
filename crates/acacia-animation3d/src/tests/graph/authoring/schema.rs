use acacia_graph::{
    ConnectionDecision, ConnectionEnd, GraphCapabilities, GraphDiagnostics, GraphDocument,
    GraphSchemaProvider, GraphValue, NodeId,
};

use crate::graph::authoring::{
    ANIMATION_GRAPH_DOMAIN_VERSION, AnimationGraphDescriptorKeys as Keys, AnimationGraphSchema,
    animation_graph_domain,
};

use super::builders::*;
use super::catalogue::{KindGraph, catalogue, kind};
use super::nodes_basic::asset;

#[test]
fn schema_describes_the_animation_graph_domain() {
    let schema = AnimationGraphSchema::new().schema();
    assert_eq!(schema.domain, animation_graph_domain());
    assert_eq!(schema.version, ANIMATION_GRAPH_DOMAIN_VERSION);
    assert_eq!(
        schema.capabilities,
        GraphCapabilities::VARIABLES | GraphCapabilities::GROUPS | GraphCapabilities::NOTES
    );
}

#[test]
fn the_schema_is_valid_and_declares_its_kinds_once() {
    let schema = AnimationGraphSchema::new().schema();
    schema.validate().unwrap();
    assert_eq!(schema.nodes.len(), 19);
    assert_eq!(schema.edges.len(), 1);
    assert_eq!(schema.edges[0].reference, reference(Keys::EDGE_POSE));
}

#[test]
fn a_playback_channel_declares_its_states_and_nothing_decides_for_it() {
    let schema = AnimationGraphSchema::new().schema();
    let channel = schema
        .nodes
        .iter()
        .find(|node| node.reference == reference(Keys::NODE_PLAYBACK_CHANNEL))
        .expect("the schema declares the playback channel");
    let properties: Vec<_> = channel
        .properties
        .iter()
        .map(|property| &property.reference)
        .collect();
    assert_eq!(properties, [&reference(Keys::PROPERTY_STATES)]);
    assert!(
        !schema
            .nodes
            .iter()
            .any(|node| node.reference == reference("acacia.animation3d.node.state_machine"))
    );
    for removed in [
        "acacia.animation3d.type.transition",
        "acacia.animation3d.type.transition_list",
    ] {
        let removed = reference(removed);
        assert!(!schema.types.iter().any(|ty| ty.reference == removed));
    }
}

#[test]
fn every_type_the_schema_names_is_declared() {
    let types = AnimationGraphSchema::new().schema().types;
    let registered = |key: &acacia_graph::DescriptorKey| {
        assert!(
            types.iter().any(|declared| &declared.reference.key == key),
            "type '{key}' is declared"
        );
    };
    for variable_type in [
        Keys::TYPE_FLOAT,
        Keys::TYPE_BOOL,
        Keys::TYPE_INT,
        Keys::TYPE_TRIGGER,
        Keys::TYPE_VEC3,
    ] {
        registered(&key(variable_type));
    }
    for kind in catalogue() {
        for port in &kind.ports {
            registered(&port.data_type.key);
        }
        for property in &kind.properties {
            registered(&property.value_type.key);
            if let Some(GraphValue::List(list)) = &property.default_value {
                registered(&list.element_type.key);
            }
        }
    }
}

#[test]
fn validation_reports_what_a_build_reports() {
    let schema = AnimationGraphSchema::new();
    let validate = |graph: &GraphDocument| {
        let mut out = GraphDiagnostics::new();
        schema.validate(graph, &mut out);
        out
    };

    let valid = KindGraph::complete(&kind(Keys::NODE_BLEND));
    compile(&valid.builder.graph).expect("complete blend compiles");
    assert!(validate(&valid.builder.graph).is_empty());

    let mut wrong_alpha = KindGraph::complete(&kind(Keys::NODE_BLEND));
    let node = wrong_alpha.node;
    wrong_alpha
        .builder
        .node_mut(node)
        .properties
        .insert(key(Keys::PROPERTY_ALPHA_PARAM), GraphValue::Bool(true));
    let failure = compile(&wrong_alpha.builder.graph).expect_err("alpha must be a variable");
    assert_eq!(validate(&wrong_alpha.builder.graph), failure.diagnostics);

    let mut self_parented = KindGraph::complete(&kind(Keys::NODE_BLEND));
    let node = self_parented.node;
    self_parented.builder.node_mut(node).parent = Some(node);
    let failure = compile(&self_parented.builder.graph).expect_err("core rejects the parent");
    assert_eq!(validate(&self_parented.builder.graph), failure.diagnostics);
    assert_eq!(
        failure.diagnostics.as_slice()[0].code,
        "graph.invalid_parent"
    );
}

#[test]
fn connection_policy_allows_pose_outputs_into_pose_inputs() {
    let (builder, rest, first, _) = connectable();
    assert_eq!(
        policy(
            &builder,
            end(&builder, rest, Keys::PORT_REST_POSE_POSE),
            end(&builder, first, Keys::PORT_BLEND_B),
        ),
        ConnectionDecision::Allowed
    );
}

#[test]
fn connection_policy_rejects_backwards_connections() {
    let (builder, rest, first, _) = connectable();
    assert_rejected(
        policy(
            &builder,
            end(&builder, first, Keys::PORT_BLEND_B),
            end(&builder, rest, Keys::PORT_REST_POSE_POSE),
        ),
        "animation3d.connection_direction",
    );
}

#[test]
fn connection_policy_rejects_mismatched_types() {
    let (mut builder, rest, first, _) = connectable();
    builder
        .node_mut(first)
        .ports
        .iter_mut()
        .find(|port| port.definition.key.as_str() == Keys::PORT_BLEND_B)
        .expect("blend input port")
        .data_type = reference(Keys::TYPE_FLOAT);
    assert_rejected(
        policy(
            &builder,
            end(&builder, rest, Keys::PORT_REST_POSE_POSE),
            end(&builder, first, Keys::PORT_BLEND_B),
        ),
        "animation3d.connection_type",
    );
}

#[test]
fn connection_policy_rejects_cycles() {
    let (builder, _, first, second) = connectable();
    assert_rejected(
        policy(
            &builder,
            end(&builder, second, Keys::PORT_BLEND_POSE),
            end(&builder, first, Keys::PORT_BLEND_B),
        ),
        "animation3d.connection_cycle",
    );
    assert_rejected(
        policy(
            &builder,
            end(&builder, first, Keys::PORT_BLEND_POSE),
            end(&builder, first, Keys::PORT_BLEND_B),
        ),
        "animation3d.connection_cycle",
    );
}

/// A rest pose feeding the first blend, whose pose feeds the second.
fn connectable() -> (GraphBuilder, NodeId, NodeId, NodeId) {
    let mut builder = GraphBuilder::new(asset("skeleton"));
    let rest = builder.instantiate(&kind(Keys::NODE_REST_POSE));
    let first = builder.instantiate(&kind(Keys::NODE_BLEND));
    let second = builder.instantiate(&kind(Keys::NODE_BLEND));
    builder.connect(&rest, &first, Keys::PORT_BLEND_A, None);
    builder.connect(&first, &second, Keys::PORT_BLEND_A, None);
    (builder, rest.id, first.id, second.id)
}

/// The port `port` of the node `node`, as an end of a proposed connection.
fn end<'a>(builder: &'a GraphBuilder, node: NodeId, port: &str) -> ConnectionEnd<'a> {
    let node = builder.graph.node(node).expect("the graph holds the node");
    let port = node
        .ports
        .iter()
        .find(|candidate| candidate.definition.key.as_str() == port)
        .expect("node declares the port");
    ConnectionEnd { node, port }
}

fn policy(
    builder: &GraphBuilder,
    output: ConnectionEnd<'_>,
    input: ConnectionEnd<'_>,
) -> ConnectionDecision {
    AnimationGraphSchema::new().connection_policy(&builder.graph, output, input)
}

fn assert_rejected(decision: ConnectionDecision, expected: &str) {
    assert!(
        matches!(&decision, ConnectionDecision::Rejected { code, .. } if code == expected),
        "expected {expected}, got {decision:?}"
    );
}
