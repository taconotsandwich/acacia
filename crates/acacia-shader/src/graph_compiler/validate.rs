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
#[path = "../tests/graph_compiler/validate/mod.rs"]
mod tests;
