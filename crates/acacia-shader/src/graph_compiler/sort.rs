//! Topological sort (Kahn's algorithm) over the graph DAG.
//!
//! Ported from the proven animation-graph compiler (`acacia-animation3d`
//! `graph/compiler.rs`). The queue is re-sorted after each step so the output
//! order is deterministic for a given graph (spec §13.1.4).

use std::collections::HashMap;

use crate::graph_compiler::CompileError;
use crate::graph_compiler::ir::{GraphIR, NodeId};

/// Produce a linear evaluation order where every node appears after all of its
/// inputs. Returns `CycleDetected` if the graph is not acyclic, or
/// `UnknownNode` if an edge references a node that does not exist.
pub fn topological_sort(graph: &GraphIR) -> Result<Vec<NodeId>, CompileError> {
    let mut forward: HashMap<NodeId, Vec<NodeId>> = HashMap::new();
    let mut in_degree: HashMap<NodeId, usize> = HashMap::new();

    for node in &graph.nodes {
        forward.entry(node.id).or_default();
        in_degree.entry(node.id).or_insert(0);
    }

    for edge in &graph.edges {
        if !in_degree.contains_key(&edge.source_node) {
            return Err(CompileError::UnknownNode(edge.source_node));
        }
        if !in_degree.contains_key(&edge.target_node) {
            return Err(CompileError::UnknownNode(edge.target_node));
        }
        forward
            .entry(edge.source_node)
            .or_default()
            .push(edge.target_node);
        *in_degree.entry(edge.target_node).or_insert(0) += 1;
    }

    let mut queue: Vec<NodeId> = in_degree
        .iter()
        .filter(|&(_, &deg)| deg == 0)
        .map(|(&id, _)| id)
        .collect();
    queue.sort_unstable();

    let mut sorted = Vec::with_capacity(graph.nodes.len());
    while let Some(id) = queue.pop() {
        sorted.push(id);
        if let Some(neighbors) = forward.get(&id) {
            for &next in neighbors {
                if let Some(deg) = in_degree.get_mut(&next) {
                    *deg -= 1;
                    if *deg == 0 {
                        queue.push(next);
                        queue.sort_unstable();
                    }
                }
            }
        }
    }

    if sorted.len() != graph.nodes.len() {
        return Err(CompileError::CycleDetected);
    }
    Ok(sorted)
}

#[cfg(test)]
#[path = "../tests/graph_compiler/sort/mod.rs"]
mod tests;
