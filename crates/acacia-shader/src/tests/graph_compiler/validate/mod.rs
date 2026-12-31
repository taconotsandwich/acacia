use super::*;
use crate::graph_compiler::ir::{EdgeIR, GraphIR, MasterType, NodeIR, PortType, PropertyIR};

fn base() -> GraphIR {
    GraphIR {
        name: "t".into(),
        master_type: MasterType::Unlit,
        nodes: vec![
            NodeIR {
                id: 1,
                kind: NodeKind::ConstVec4([1.0, 1.0, 1.0, 1.0]),
            },
            NodeIR {
                id: 100,
                kind: NodeKind::Master,
            },
        ],
        edges: vec![EdgeIR {
            source_node: 1,
            source_port: 0,
            target_node: 100,
            target_port: 0,
        }],
        properties: vec![],
    }
}

#[test]
fn valid_graph_has_no_errors() {
    assert!(validate_structure(&base()).is_empty());
}

#[test]
fn flags_duplicate_edge() {
    let mut g = base();
    g.edges.push(g.edges[0]);
    assert!(
        validate_structure(&g)
            .iter()
            .any(|e| matches!(e, CompileError::DuplicateEdge { .. }))
    );
}

#[test]
fn flags_two_distinct_edges_into_one_input_port() {
    // Two edges from *different* sources into the same (target, port) must be
    // rejected — an input port is single-valued. Previously only exact
    // duplicates were caught, so the second connection was silently dropped.
    let mut g = base();
    g.nodes.push(NodeIR {
        id: 2,
        kind: NodeKind::ConstVec4([0.0, 1.0, 0.0, 1.0]),
    });
    g.edges.push(EdgeIR {
        source_node: 2,
        source_port: 0,
        target_node: 100,
        target_port: 0,
    });
    assert!(
        validate_structure(&g)
            .iter()
            .any(|e| matches!(e, CompileError::DuplicateEdge { target: 100, port: 0 }))
    );
}

#[test]
fn flags_duplicate_property_name() {
    let mut g = base();
    g.properties.push(PropertyIR {
        name: "Roughness".into(),
        port_type: PortType::Float,
        default_value: None,
        texture_color_space: Default::default(),
        texture_wrap_mode: Default::default(),
    });
    g.properties.push(PropertyIR {
        name: "Roughness".into(),
        port_type: PortType::Float,
        default_value: None,
        texture_color_space: Default::default(),
        texture_wrap_mode: Default::default(),
    });
    assert!(
        validate_structure(&g)
            .iter()
            .any(|e| matches!(e, CompileError::DuplicateProperty(name) if name == "Roughness"))
    );
}

#[test]
fn flags_duplicate_node_id() {
    let mut g = base();
    g.nodes.push(NodeIR {
        id: 1,
        kind: NodeKind::ConstFloat(0.0),
    });
    assert!(
        validate_structure(&g)
            .iter()
            .any(|e| matches!(e, CompileError::DuplicateNode(1)))
    );
}

#[test]
fn collects_multiple_errors_at_once() {
    let mut g = base();
    g.nodes.retain(|n| !matches!(n.kind, NodeKind::Master)); // no master
    g.edges.push(EdgeIR {
        source_node: 7, // unknown
        source_port: 0,
        target_node: 1,
        target_port: 0,
    });
    let errors = validate_structure(&g);
    assert!(errors.len() >= 2);
}
