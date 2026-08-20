//! Dead node elimination (spec §7.1 stage 4).
//!
//! A node affects the output only if there is a directed path from it to the
//! master node. We compute that reachable set with a backward BFS from the
//! master over the graph edges; everything else is dead and dropped before
//! emission (with a warning).

use std::collections::{HashSet, VecDeque};

use crate::graph_compiler::ir::{GraphIR, NodeId};

/// The set of nodes reachable (backwards) from `master_id`, i.e. every node
/// that contributes to the master's inputs, plus the master itself.
pub fn reachable_from_master(graph: &GraphIR, master_id: NodeId) -> HashSet<NodeId> {
    let mut reachable = HashSet::new();
    let mut queue = VecDeque::new();
    reachable.insert(master_id);
    queue.push_back(master_id);

    while let Some(node) = queue.pop_front() {
        for edge in &graph.edges {
            if edge.target_node == node && reachable.insert(edge.source_node) {
                queue.push_back(edge.source_node);
            }
        }
    }

    reachable
}

#[cfg(test)]
#[path = "../tests/graph_compiler/dce/mod.rs"]
mod tests;
