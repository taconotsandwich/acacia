use super::*;
use crate::graph::ast::{AstConnection, AstNode, GraphAst};
use acacia_core::AssetId;

fn make_node(id: u64, node_type: &str) -> AstNode {
    AstNode {
        id,
        node_type: node_type.into(),
        position: [0.0, 0.0],
        properties: std::collections::HashMap::new(),
        clip_ref: None,
    }
}

#[test]
fn test_validate_no_output() {
    let ast = GraphAst {
        nodes: vec![make_node(1, "PlayClip")],
        connections: Vec::new(),
        parameters: Vec::new(),
        skeleton_id: AssetId::default(),
    };
    let errors = validate(&ast);
    assert!(errors
        .iter()
        .any(|e| matches!(e, ValidationError::NoOutput)));
}

#[test]
fn test_validate_cycle_detection() {
    let ast = GraphAst {
        nodes: vec![
            make_node(1, "PlayClip"),
            make_node(2, "Blend"),
            make_node(3, "Output"),
        ],
        connections: vec![
            AstConnection {
                from_node: 1,
                from_port: "pose".into(),
                to_node: 2,
                to_port: "a".into(),
            },
            AstConnection {
                from_node: 2,
                from_port: "out".into(),
                to_node: 1,
                to_port: "input".into(),
            },
        ],
        parameters: Vec::new(),
        skeleton_id: AssetId::default(),
    };
    let errors = validate(&ast);
    assert!(errors
        .iter()
        .any(|e| matches!(e, ValidationError::Cycle(_))));
}
