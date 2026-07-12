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
mod tests {
    use super::*;
    use crate::graph_compiler::ir::{EdgeIR, GraphIR, MasterType, NodeIR, NodeKind};

    #[test]
    fn keeps_only_connected_nodes() {
        // 1 -> 100(master); 2 and 3 are disconnected.
        let g = GraphIR {
            name: "t".into(),
            master_type: MasterType::Unlit,
            nodes: vec![
                NodeIR {
                    id: 1,
                    kind: NodeKind::ConstVec4([0.1, 0.1, 0.1, 1.0]),
                },
                NodeIR {
                    id: 2,
                    kind: NodeKind::ConstFloat(0.5),
                },
                NodeIR {
                    id: 3,
                    kind: NodeKind::ConstVec3([0.9, 0.9, 0.9]),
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
        };
        let reachable = reachable_from_master(&g, 100);
        assert!(reachable.contains(&1));
        assert!(reachable.contains(&100));
        assert!(!reachable.contains(&2));
        assert!(!reachable.contains(&3));
    }
}
