//! A node and its subtree as the world held them, kept so an edit applied
//! outside the undo history can be put back.

use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_node::{NODE_FILE_FORMAT, NodeFile, NodeHeader, NodeSettings, validate_dimension_edge_kinds};
use uuid::Uuid;

use super::command_state::{EditorCommand, WorldState};
use super::node_validation::validate_node_graph;
use super::{EditorState, EditorStateError, Node, dimension_label};

/// A node with its subtree as the world held it: each node as authored,
/// where each sat in the world's node list, and the order of every child of
/// the node's parent.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NodeSnapshot {
    /// The node and its descendants, in the world's order.
    nodes: Vec<Node>,
    /// Which of `nodes` the snapshot was taken of.
    root: usize,
    /// Where each of `nodes` sat in the world's node list.
    indices: Vec<usize>,
    /// The order of each child of the node's parent, the node among them.
    sibling_orders: BTreeMap<String, i32>,
}

impl NodeSnapshot {
    /// The node the snapshot was taken of.
    pub(crate) fn root(&self) -> &Node {
        &self.nodes[self.root]
    }

    /// Where each node sat in the world's node list, in the order of
    /// [`Self::node_file`]'s nodes.
    pub(crate) fn indices(&self) -> &[usize] {
        &self.indices
    }

    /// The order of each child of the node's parent, by node id.
    pub(crate) fn sibling_orders(&self) -> &BTreeMap<String, i32> {
        &self.sibling_orders
    }

    /// The snapshot's nodes as one node file. A file names no node outside
    /// it, so the node has no parent there: [`Self::root`] holds it.
    pub(crate) fn node_file(&self) -> Result<NodeFile, EditorStateError> {
        let header = NodeHeader {
            id: Uuid::nil(),
            name: String::new(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        };
        rooted_node_file(&self.nodes, &self.root().id, header)
    }

    /// The snapshot whose nodes `file` holds, with what a file cannot say:
    /// the node's parent, where each node sat in the world's node list and
    /// the order of each child of that parent. `None` unless `file` holds
    /// one node without a parent and `indices` one place for each node.
    pub(crate) fn from_node_file(
        file: NodeFile,
        parent_id: Option<String>,
        indices: Vec<usize>,
        sibling_orders: BTreeMap<String, i32>,
    ) -> Option<Self> {
        let mut nodes: Vec<Node> = file.nodes.into_iter().map(Node::from_node_data).collect();
        let mut roots = (0..nodes.len()).filter(|index| nodes[*index].parent_id.is_none());
        let root = roots.next()?;
        if roots.next().is_some() || indices.len() != nodes.len() {
            return None;
        }
        nodes[root].parent_id = parent_id;
        nodes[root].refresh_inspector_fields();
        Some(Self {
            nodes,
            root,
            indices,
            sibling_orders,
        })
    }
}

/// Refuse `node_id` in `nodes` under a parent of a kind the hierarchy does
/// not allow it under.
fn check_parent_kind(nodes: &[Arc<Node>], node_id: &str) -> Result<(), EditorStateError> {
    let find = |id: &str| nodes.iter().find(|node| node.id == id);
    let Some(node) = find(node_id) else {
        return Ok(());
    };
    let Some(parent) = node.parent_id.as_deref().and_then(find) else {
        return Ok(());
    };
    validate_dimension_edge_kinds(node.dimension(), parent.dimension()).map_err(|_| {
        EditorStateError::MixedDimensionReparent {
            child: node.id.clone(),
            child_dim: dimension_label(node.dimension()),
            parent: parent.id.clone(),
            parent_dim: dimension_label(parent.dimension()),
        }
    })
}

/// The node file of `nodes`, in which `root_id` has no parent.
pub(super) fn rooted_node_file<'a>(
    nodes: impl IntoIterator<Item = &'a Node>,
    root_id: &str,
    header: NodeHeader,
) -> Result<NodeFile, EditorStateError> {
    let nodes = nodes
        .into_iter()
        .map(|node| {
            let mut data = node.to_node_data()?;
            if node.id == root_id {
                data.parent = None;
            }
            Ok(data)
        })
        .collect::<Result<Vec<_>, EditorStateError>>()?;
    Ok(NodeFile { header, nodes })
}

impl EditorState {
    /// The authored node `node_id` and its descendants, in the world's
    /// order, each with its place in the world's node list.
    pub(super) fn subtree(&self, node_id: &str) -> Result<Vec<(usize, &Node)>, EditorStateError> {
        if !self.nodes.iter().any(|node| node.id == node_id) {
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        }
        let ids = self.descendant_ids(node_id);
        Ok(self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| ids.contains(&node.id))
            .map(|(index, node)| (index, &**node))
            .collect())
    }

    /// The authored node that holds what the world says of `node_id`: the
    /// node itself, or the root of the instance that expands it.
    pub(crate) fn authored_holder_id(&self, node_id: &str) -> Option<&str> {
        match self.expansion.get(node_id) {
            Some(meta) => Some(meta.instance_root_id.as_str()),
            None => self
                .nodes
                .iter()
                .find(|node| node.id == node_id)
                .map(|node| node.id.as_str()),
        }
    }

    /// The authored node `node_id` with its subtree as the world holds it.
    pub(crate) fn capture_node_snapshot(&self, node_id: &str) -> Result<NodeSnapshot, EditorStateError> {
        let subtree = self.subtree(node_id)?;
        let root = subtree
            .iter()
            .position(|(_, node)| node.id == node_id)
            .ok_or_else(|| EditorStateError::InvalidNodeId(node_id.to_string()))?;
        let parent = &subtree[root].1.parent_id;
        let sibling_orders = self
            .nodes
            .iter()
            .filter(|node| node.parent_id == *parent)
            .map(|node| (node.id.clone(), node.order))
            .collect();
        Ok(NodeSnapshot {
            nodes: subtree.iter().map(|(_, node)| (*node).clone()).collect(),
            root,
            indices: subtree.iter().map(|(index, _)| *index).collect(),
            sibling_orders,
        })
    }

    /// Put the nodes of `snapshot` back where it holds them, in one undoable
    /// command. A node the world lost returns whole, at its place in the
    /// node list. One still in the world returns to its parent, order and
    /// local transform, and keeps the rest of what it holds. Each child of
    /// the snapshot's parent takes its order back.
    pub(crate) fn restore_node_snapshot(&mut self, snapshot: &NodeSnapshot) -> Result<(), EditorStateError> {
        let mut after = self.current_world_state();
        for (captured, index) in snapshot.nodes.iter().zip(&snapshot.indices) {
            match after
                .nodes
                .iter_mut()
                .find(|node| node.id == captured.id)
                .map(Arc::make_mut)
            {
                Some(node) => {
                    node.parent_id.clone_from(&captured.parent_id);
                    node.order = captured.order;
                    node.position = captured.position;
                    node.rotation = captured.rotation;
                    node.scale = captured.scale;
                    node.transform_2d.clone_from(&captured.transform_2d);
                    node.refresh_inspector_fields();
                }
                None => {
                    let at = (*index).min(after.nodes.len());
                    after.nodes.insert(at, Arc::new(captured.clone()));
                }
            }
        }
        let parent = &snapshot.root().parent_id;
        for node in after.nodes.iter_mut().filter(|node| node.parent_id == *parent) {
            if let Some(order) = snapshot.sibling_orders.get(&node.id) {
                let node = Arc::make_mut(node);
                node.order = *order;
                node.refresh_inspector_fields();
            }
        }
        validate_node_graph(&after.nodes)?;
        for captured in &snapshot.nodes {
            check_parent_kind(&after.nodes, &captured.id)?;
        }
        self.put_back(after, "Restore nodes");
        Ok(())
    }

    /// Put the component `component` back on `node_id` as `snapshot` holds
    /// it, with the references the node lost, in one undoable command. A
    /// removal on a node an instance expands is written in the overrides of
    /// the instance's root, so there those return as the snapshot holds them.
    pub(crate) fn restore_removed_component(
        &mut self,
        snapshot: &NodeSnapshot,
        node_id: &str,
        component: &str,
    ) -> Result<(), EditorStateError> {
        let captured = snapshot.root();
        let index = self
            .nodes
            .iter()
            .position(|node| node.id == captured.id)
            .ok_or_else(|| EditorStateError::InvalidNodeId(captured.id.clone()))?;
        let mut after = self.current_world_state();
        let node = Arc::make_mut(&mut after.nodes[index]);
        if self.expansion.contains_key(node_id) {
            node.overrides.clone_from(&captured.overrides);
        } else {
            let value = captured
                .components
                .get(component)
                .ok_or_else(|| EditorStateError::ComponentNotAttached(component.to_string()))?;
            node.components.insert(component.to_string(), value.clone());
            for (rid, entry) in captured.refs.entries() {
                if node.refs.get(rid).is_none() {
                    node.refs
                        .insert(rid, entry.clone())
                        .map_err(|error| EditorStateError::InvalidReferenceGraph {
                            node_id: captured.id.clone(),
                            message: error.to_string(),
                        })?;
                }
            }
        }
        self.put_back(after, "Restore component");
        Ok(())
    }

    fn put_back(&mut self, after: WorldState, label: &str) {
        if after.nodes == self.nodes {
            return;
        }
        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: label.to_string(),
            before: self.current_world_state(),
            after,
        });
    }
}
