//! Moving nodes between parents and arranging a parent's children.

use super::{GraphCommandError, GraphCommandOutcome, affected, require_node_mut, require_nodes};
use crate::{GraphDocument, GraphElementId, NodeId};

pub(super) fn set_node_parent(
    graph: &mut GraphDocument,
    node: NodeId,
    parent: Option<NodeId>,
    order: Option<i32>,
) -> Result<GraphCommandOutcome, GraphCommandError> {
    if let Some(parent) = parent {
        require_nodes(graph, [parent])?;
        if graph.subtree(node).contains(&parent) {
            return Err(GraphCommandError::ParentCycle { node, parent });
        }
    }
    let target = require_node_mut(graph, node)?;
    target.parent = parent;
    target.order = order;
    Ok(affected([GraphElementId::Node(node)]))
}

pub(super) fn reorder_children(
    graph: &mut GraphDocument,
    parent: NodeId,
    children: &[NodeId],
) -> Result<GraphCommandOutcome, GraphCommandError> {
    require_nodes(graph, [parent])?;
    for (order, child) in children.iter().enumerate() {
        let node = require_node_mut(graph, *child)?;
        if node.parent != Some(parent) {
            return Err(GraphCommandError::NotAChild {
                parent,
                node: *child,
            });
        }
        node.order = Some(order as i32);
    }
    Ok(affected(children.iter().copied().map(GraphElementId::Node)))
}
