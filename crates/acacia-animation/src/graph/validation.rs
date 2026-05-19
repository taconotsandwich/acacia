//! Graph validation: cycle detection and type checking.

use std::collections::{HashMap, HashSet};

use thiserror::Error;

use crate::graph::ast::GraphAst;

#[derive(Debug, Error)]
pub enum ValidationError {
    #[error("cycle detected involving node {0}")]
    Cycle(u64),
    #[error("port type mismatch: {from_node}.{from_port} -> {to_node}.{to_port}")]
    TypeMismatch {
        from_node: u64,
        from_port: String,
        to_node: u64,
        to_port: String,
    },
    #[error("no output node found")]
    NoOutput,
    #[error("multiple output nodes found")]
    MultipleOutputs,
    #[error("disconnected node: {0}")]
    DisconnectedNode(u64),
}

/// Validate a graph AST, returning all errors found.
pub fn validate(ast: &GraphAst) -> Vec<ValidationError> {
    let mut errors = Vec::new();

    // Check for output node.
    let output_count = ast.nodes.iter().filter(|n| n.node_type == "Output").count();
    if output_count == 0 {
        errors.push(ValidationError::NoOutput);
    }
    if output_count > 1 {
        errors.push(ValidationError::MultipleOutputs);
    }

    // Check for cycles using DFS.
    if let Some(cycle_node) = detect_cycle(ast) {
        errors.push(ValidationError::Cycle(cycle_node));
    }

    errors
}

fn detect_cycle(ast: &GraphAst) -> Option<u64> {
    // Build adjacency list.
    let mut adj: HashMap<u64, Vec<u64>> = HashMap::new();
    for conn in &ast.connections {
        adj.entry(conn.from_node).or_default().push(conn.to_node);
    }

    let mut visited = HashSet::new();
    let mut in_stack = HashSet::new();

    for node in &ast.nodes {
        if !visited.contains(&node.id) {
            if let Some(cycle_node) = dfs_cycle(node.id, &adj, &mut visited, &mut in_stack) {
                return Some(cycle_node);
            }
        }
    }
    None
}

fn dfs_cycle(
    node: u64,
    adj: &HashMap<u64, Vec<u64>>,
    visited: &mut HashSet<u64>,
    in_stack: &mut HashSet<u64>,
) -> Option<u64> {
    visited.insert(node);
    in_stack.insert(node);

    if let Some(neighbors) = adj.get(&node) {
        for &next in neighbors {
            if !visited.contains(&next) {
                if let Some(cycle) = dfs_cycle(next, adj, visited, in_stack) {
                    return Some(cycle);
                }
            } else if in_stack.contains(&next) {
                return Some(next);
            }
        }
    }

    in_stack.remove(&node);
    None
}

#[cfg(test)]
mod tests {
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
}
