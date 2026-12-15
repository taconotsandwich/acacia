use acacia_core::{DiagnosticSeverity, PortCapacity};
use acacia_graph::{
    EdgeId, GraphEdge, GraphElementId, GraphEndpoint, GraphListValue, GraphSourceDocument, GraphValue, NodeId,
    VariableId, descriptor, validate_core,
};
use proptest::prelude::*;

const RICH: &[u8] = include_bytes!("../fixtures/rich.acaciadata");

fn fixture_graph() -> acacia_graph::GraphDocument {
    GraphSourceDocument::parse(RICH).unwrap().into_graph()
}

fn has_code(diagnostics: &acacia_graph::GraphDiagnostics, code: &str) -> bool {
    diagnostics.iter().any(|diagnostic| diagnostic.code == code)
}

#[test]
fn ids_are_unique_across_element_kinds() {
    let mut graph = fixture_graph();
    graph.edges[0].id = EdgeId::from_uuid(graph.nodes[0].id.value());
    let diagnostics = validate_core(&graph);
    assert!(has_code(&diagnostics, "graph.duplicate_element_id"));
}

#[test]
fn missing_endpoint_and_wrong_port_owner_are_errors() {
    let mut graph = fixture_graph();
    graph.edges[0].to.node = NodeId::new();
    assert!(has_code(&validate_core(&graph), "graph.missing_endpoint_node"));

    let mut graph = fixture_graph();
    graph.edges[0].to.node = graph.nodes[0].id;
    assert!(has_code(&validate_core(&graph), "graph.invalid_endpoint_port"));
}

#[test]
fn mixed_boundary_and_port_endpoint_is_rejected() {
    let mut graph = fixture_graph();
    graph.edges[0].to.port = None;
    assert!(has_code(&validate_core(&graph), "graph.mixed_endpoint_kind"));
}

#[test]
fn core_does_not_assume_acyclicity_or_reject_self_boundary_edges() {
    let mut graph = fixture_graph();
    graph.edges.clear();
    let node = graph.nodes[0].id;
    graph.edges.push(GraphEdge {
        id: EdgeId::new(),
        kind: acacia_graph::descriptor("acacia.graph.edge.transition").unwrap(),
        from: GraphEndpoint { node, port: None },
        to: GraphEndpoint { node, port: None },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    });
    assert!(!validate_core(&graph).has_errors());
}

#[test]
fn dangling_references_in_port_and_variable_defaults_are_rejected() {
    let mut graph = fixture_graph();
    graph.nodes[1].ports[0].default_value = Some(GraphValue::Node(NodeId::new()));
    graph.variables[0].default_value = Some(GraphValue::Variable(VariableId::new()));
    let diagnostics = validate_core(&graph);
    assert!(has_code(&diagnostics, "graph.missing_node_reference"));
    assert!(has_code(&diagnostics, "graph.missing_variable_reference"));
}

#[test]
fn a_nil_reference_names_nothing_rather_than_something_missing() {
    let mut graph = fixture_graph();
    graph.nodes[1].ports[0].default_value = Some(GraphValue::Node(NodeId::NIL));
    graph.variables[0].default_value = Some(GraphValue::Variable(VariableId::NIL));
    let diagnostics = validate_core(&graph);
    assert!(!has_code(&diagnostics, "graph.missing_node_reference"));
    assert!(!has_code(&diagnostics, "graph.missing_variable_reference"));
}

#[test]
fn graph_level_setting_errors_have_no_fake_element() {
    let mut graph = fixture_graph();
    graph
        .settings
        .insert("acacia.test.invalid".parse().unwrap(), GraphValue::F64(f64::NAN));
    let diagnostics = validate_core(&graph);
    let diagnostic = diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "graph.non_finite_value")
        .unwrap();
    assert_eq!(diagnostic.severity, DiagnosticSeverity::Error);
    assert_eq!(diagnostic.element, None);
}

#[test]
fn negative_note_size_is_rejected() {
    let mut graph = fixture_graph();
    graph.notes[0].size = [-1.0, 10.0];
    assert!(has_code(&validate_core(&graph), "graph.invalid_geometry"));
}

#[test]
fn dangling_references_inside_list_values_are_rejected() {
    let mut graph = fixture_graph();
    graph.nodes[0].properties.insert(
        "acacia.test.targets".parse().unwrap(),
        GraphValue::List(GraphListValue {
            element_type: descriptor("acacia.graph.node").unwrap(),
            values: vec![GraphValue::Node(NodeId::new())],
        }),
    );
    assert!(has_code(&validate_core(&graph), "graph.missing_node_reference"));
}

proptest! {
    #[test]
    fn capacity_is_enforced_for_any_edge_count(count in 0usize..6, capacity_index in 0u8..3) {
        let mut graph = fixture_graph();
        let capacity = match capacity_index {
            0 => PortCapacity::None,
            1 => PortCapacity::Single,
            _ => PortCapacity::Multi,
        };
        graph.nodes[1].ports[0].capacity = capacity;
        let prototype = graph.edges[0].clone();
        graph.edges.clear();
        for _ in 0..count {
            let mut edge = prototype.clone();
            edge.id = EdgeId::new();
            graph.edges.push(edge);
        }
        let diagnostics = validate_core(&graph);
        let capacity_error = diagnostics.iter().any(|diagnostic| {
            matches!(
                diagnostic.element,
                Some(GraphElementId::Port(id)) if id == graph.nodes[1].ports[0].id
            ) && diagnostic.code.starts_with("graph.port_capacity_")
        });
        let expected = match capacity {
            PortCapacity::None => count > 0,
            PortCapacity::Single => count > 1,
            PortCapacity::Multi => false,
        };
        prop_assert_eq!(capacity_error, expected);
    }
}

#[test]
fn output_port_capacity_counts_outgoing_edges_and_zero_height_group_is_valid() {
    let mut graph = fixture_graph();
    graph.groups[0].bounds = [0.0, 0.0, 0.0, 0.0];
    assert!(!validate_core(&graph).has_errors());

    graph.nodes[0].ports[0].capacity = PortCapacity::Single;
    let mut second = graph.edges[0].clone();
    second.id = EdgeId::new();
    graph.edges.push(second);
    let diagnostics = validate_core(&graph);
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "graph.port_capacity_single"
            && diagnostic.element == Some(GraphElementId::Port(graph.nodes[0].ports[0].id))
    }));
}
