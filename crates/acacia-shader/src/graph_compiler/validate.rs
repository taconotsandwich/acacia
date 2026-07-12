//! Structural validation (spec §7.1 stage 2).
//!
//! Checks that are independent of WGSL emission: exactly one master node, no
//! duplicate node ids, edges reference existing nodes, no duplicate edges, no
//! duplicate property names. Errors are *collected* and returned as a batch so
//! the author sees every problem at once rather than one-at-a-time.
//!
//! Cycle detection lives in [`super::sort`] (it falls out of the topological
//! sort); full edge type-checking arrives with the type lattice in a later
//! milestone.

use std::collections::HashSet;

use crate::graph_compiler::ir::{GraphIR, NodeKind};
use crate::graph_compiler::CompileError;

/// Run all structural checks and return every error found (empty == valid).
pub fn validate_structure(graph: &GraphIR) -> Vec<CompileError> {
    let mut errors = Vec::new();

    let master_count = graph
        .nodes
        .iter()
        .filter(|n| matches!(n.kind, NodeKind::Master))
        .count();
    match master_count {
        0 => errors.push(CompileError::NoMaster),
        1 => {}
        _ => errors.push(CompileError::MultipleMasters),
    }

    let mut seen_ids = HashSet::new();
    for node in &graph.nodes {
        if !seen_ids.insert(node.id) {
            errors.push(CompileError::DuplicateNode(node.id));
        }
    }

    for edge in &graph.edges {
        if !seen_ids.contains(&edge.source_node) {
            errors.push(CompileError::UnknownNode(edge.source_node));
        }
        if !seen_ids.contains(&edge.target_node) {
            errors.push(CompileError::UnknownNode(edge.target_node));
        }
    }

    // An input port is single-valued: it accepts exactly one incoming edge. Key
    // duplicate detection on `(target_node, target_port)` only — this catches
    // both exact-duplicate edges and two edges from *different* sources fanning
    // into the same port (the latter would otherwise pass and silently drop one
    // connection, since `emit::input` resolves a port with `.find()` and the
    // first-declared edge wins).
    let mut seen_targets = HashSet::new();
    for edge in &graph.edges {
        let key = (edge.target_node, edge.target_port);
        if !seen_targets.insert(key) {
            errors.push(CompileError::DuplicateEdge {
                target: edge.target_node,
                port: edge.target_port,
            });
        }
    }

    let mut seen_props = HashSet::new();
    for prop in &graph.properties {
        if !seen_props.insert(prop.name.as_str()) {
            errors.push(CompileError::DuplicateProperty(prop.name.clone()));
        }
    }

    errors
}

#[cfg(test)]
mod tests {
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
        assert!(validate_structure(&g)
            .iter()
            .any(|e| matches!(e, CompileError::DuplicateEdge { .. })));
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
        assert!(validate_structure(&g).iter().any(|e| matches!(
            e,
            CompileError::DuplicateEdge {
                target: 100,
                port: 0
            }
        )));
    }

    #[test]
    fn flags_duplicate_property_name() {
        let mut g = base();
        g.properties.push(PropertyIR {
            name: "Roughness".into(),
            port_type: PortType::Float,
        });
        g.properties.push(PropertyIR {
            name: "Roughness".into(),
            port_type: PortType::Float,
        });
        assert!(validate_structure(&g)
            .iter()
            .any(|e| matches!(e, CompileError::DuplicateProperty(name) if name == "Roughness")));
    }

    #[test]
    fn flags_duplicate_node_id() {
        let mut g = base();
        g.nodes.push(NodeIR {
            id: 1,
            kind: NodeKind::ConstFloat(0.0),
        });
        assert!(validate_structure(&g)
            .iter()
            .any(|e| matches!(e, CompileError::DuplicateNode(1))));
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
}
