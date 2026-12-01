use std::collections::HashSet;

use acacia_core::PortDirection;
use acacia_graph::{ConnectionDecision, ConnectionEnd, GraphDocument, NodeId};

/// Whether an author may draw a pose edge from `output` to `input`. Port
/// capacity stays with graph transactions, which see the whole edit; this
/// answers only what the Animation Graph itself forbids.
pub(super) fn connection_policy(
    graph: &GraphDocument,
    output: ConnectionEnd<'_>,
    input: ConnectionEnd<'_>,
) -> ConnectionDecision {
    let (from, to) = (output.port, input.port);
    if from.direction != PortDirection::Output || to.direction != PortDirection::Input {
        return rejected(
            "animation3d.connection_direction",
            "a pose edge must run from an output port to an input port".into(),
        );
    }
    if from.data_type.key != to.data_type.key {
        return rejected(
            "animation3d.connection_type",
            format!(
                "cannot connect a '{}' output to a '{}' input",
                from.data_type.key, to.data_type.key
            ),
        );
    }
    if reaches(graph, input.node.id, output.node.id) {
        return rejected(
            "animation3d.connection_cycle",
            "the connection would make the pose graph cyclic".into(),
        );
    }
    ConnectionDecision::Allowed
}

/// Whether following edges downstream from `start` arrives at `goal`.
fn reaches(graph: &GraphDocument, start: NodeId, goal: NodeId) -> bool {
    let mut pending = vec![start];
    let mut visited = HashSet::new();
    while let Some(node) = pending.pop() {
        if node == goal {
            return true;
        }
        if visited.insert(node) {
            pending.extend(
                graph
                    .edges
                    .iter()
                    .filter(|edge| edge.from.node == node)
                    .map(|edge| edge.to.node),
            );
        }
    }
    false
}

fn rejected(code: &str, message: String) -> ConnectionDecision {
    ConnectionDecision::Rejected {
        code: code.into(),
        message,
    }
}
