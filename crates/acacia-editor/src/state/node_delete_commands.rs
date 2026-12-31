use std::collections::HashSet;
use std::sync::Arc;

use super::command_state::{EditorCommand, SelectionState};
use super::console::ConsoleEntry;
use super::node_hierarchy_commands::place_among_siblings;
use super::node_placement::DimensionEdgeFraming;
use super::node_validation::validate_node_graph;
use super::{EditorState, EditorStateError, Node};

impl EditorState {
    pub fn delete_selected_node(&mut self) {
        if self.selected_node_id.is_empty() {
            self.push_console_entry(ConsoleEntry::warn("Select a node before deleting.", "world nodes"));
            return;
        }

        let Some(node) = self.nodes.iter().find(|node| node.id == self.selected_node_id).cloned() else {
            self.push_console_entry(ConsoleEntry::warn("Selected node no longer exists.", "world nodes"));
            return;
        };

        if node.parent_id.is_none() && self.root_node_ids().len() == 1 {
            self.push_console_entry(ConsoleEntry::warn("Root node cannot be deleted.", "world nodes"));
            return;
        }

        let deleted_ids: HashSet<String> = self.descendant_ids(&node.id).into_iter().collect();
        let after_nodes = self
            .nodes
            .iter()
            .filter(|candidate| !deleted_ids.contains(&candidate.id))
            .cloned()
            .collect::<Vec<_>>();

        // Select a fallback (parent, else a surviving sibling) instead of
        // clearing the selection outright (finding E29): the deleted node's
        // parent is never among its own descendants, so it always survives a
        // single-node delete.
        let fallback = fallback_selection_after_delete(&self.nodes, &deleted_ids, &node);

        let mut after = self.current_world_state();
        after.nodes = after_nodes.into();
        after.selection = fallback.map(SelectionState::node).unwrap_or_else(SelectionState::empty);
        after.viewport_status = format!("Deleted node: {}", node.name);

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Delete node {}", node.name),
            before: self.current_world_state(),
            after,
        });
    }

    /// Delete every node in `ids` (and each of their subtrees) in one undoable
    /// command. Unknown ids are skipped, duplicates collapse, and overlapping
    /// selections (a node and one of its ancestors) delete once. The single-root
    /// invariant is upheld: a request that would remove every root is refused as
    /// a no-op with a console warning, mirroring [`Self::delete_selected_node`].
    pub fn delete_nodes(&mut self, ids: &[&str]) -> Result<(), EditorStateError> {
        let mut targets: Vec<String> = Vec::new();
        for id in ids {
            if self.nodes.iter().any(|node| node.id == *id) && !targets.iter().any(|existing| existing == *id) {
                targets.push((*id).to_string());
            }
        }
        if targets.is_empty() {
            self.push_console_entry(ConsoleEntry::warn("Select a node before deleting.", "world nodes"));
            return Ok(());
        }

        let mut deleted_ids: HashSet<String> = HashSet::new();
        for id in &targets {
            for descendant in self.descendant_ids(id) {
                deleted_ids.insert(descendant);
            }
        }

        let after_nodes = self
            .nodes
            .iter()
            .filter(|node| !deleted_ids.contains(&node.id))
            .cloned()
            .collect::<Vec<_>>();

        let had_root = self.nodes.iter().any(|node| node.parent_id.is_none());
        let keeps_root = after_nodes.iter().any(|node| node.parent_id.is_none());
        if had_root && !keeps_root {
            self.push_console_entry(ConsoleEntry::warn("Cannot delete every root node.", "world nodes"));
            return Ok(());
        }

        let (label, status) = if targets.len() == 1 {
            let name = self
                .nodes
                .iter()
                .find(|node| node.id == targets[0])
                .map(|node| node.name.clone())
                .unwrap_or_default();
            (format!("Delete node {name}"), format!("Deleted node: {name}"))
        } else {
            let count = targets.len();
            (format!("Delete {count} nodes"), format!("Deleted {count} nodes"))
        };

        // Select a fallback keyed off the first target's parent chain (finding
        // E29), same rationale as the single-node path above.
        let anchor = self.nodes.iter().find(|node| node.id == targets[0]).cloned();
        let fallback = anchor
            .as_ref()
            .and_then(|anchor| fallback_selection_after_delete(&self.nodes, &deleted_ids, anchor));

        let mut after = self.current_world_state();
        after.nodes = after_nodes.into();
        after.selection = fallback.map(SelectionState::node).unwrap_or_else(SelectionState::empty);
        after.viewport_status = status;

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label,
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }
}

impl EditorState {
    /// Delete `id` alone in one undoable command: its children take its
    /// place among its parent's children, in their order, each keeping its
    /// world transform. A lone root with no children stays, as in
    /// [`Self::delete_nodes`].
    pub(crate) fn delete_node_keeping_children(&mut self, id: &str) -> Result<(), EditorStateError> {
        let Some(node) = self.nodes.iter().find(|node| node.id == id).cloned() else {
            self.push_console_entry(ConsoleEntry::warn(
                format!("Node '{id}' no longer exists."),
                "world nodes",
            ));
            return Err(EditorStateError::InvalidNodeId(id.to_string()));
        };
        let mut children: Vec<&Node> = self
            .nodes
            .iter()
            .filter(|child| child.parent_id.as_deref() == Some(id))
            .map(|child| &**child)
            .collect();
        children.sort_by_key(|child| child.order);
        let children: Vec<String> = children.into_iter().map(|child| child.id.clone()).collect();
        let parent = node.parent_id.as_deref();
        if parent.is_none() && children.is_empty() && self.root_node_ids().len() == 1 {
            self.push_console_entry(ConsoleEntry::warn("Cannot delete every root node.", "world nodes"));
            return Ok(());
        }
        let mut after = self.current_world_state();
        for child in &children {
            let dimension = self.node_dimension_for_id(child);
            self.check_dimension_edge(DimensionEdgeFraming::Reparent { child_id: child }, dimension, parent)?;
            self.keep_world_transform(&mut after.nodes, child, parent)?;
            if let Some(lifted) = after
                .nodes
                .iter_mut()
                .find(|candidate| candidate.id == *child)
                .map(Arc::make_mut)
            {
                lifted.parent_id = node.parent_id.clone();
            }
        }
        let slot = sibling_slot(&self.nodes, &node);
        after.nodes.retain(|candidate| candidate.id != id);
        for (offset, child) in children.iter().enumerate() {
            place_among_siblings(&mut after.nodes, child, parent, slot + offset);
        }
        validate_node_graph(&after.nodes)?;
        let deleted = HashSet::from([id.to_string()]);
        let fallback = children
            .first()
            .cloned()
            .or_else(|| fallback_selection_after_delete(&self.nodes, &deleted, &node));
        after.selection = fallback.map(SelectionState::node).unwrap_or_else(SelectionState::empty);
        after.viewport_status = format!("Deleted node: {}", node.name);
        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Delete node {}", node.name),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }
}

/// The index of `node` among its siblings, by order.
fn sibling_slot(nodes: &[Arc<Node>], node: &Node) -> usize {
    nodes
        .iter()
        .filter(|sibling| sibling.parent_id == node.parent_id && sibling.order < node.order)
        .count()
}

/// Choose what should become selected after deleting `target` (and its
/// subtree, along with anything else already in `deleted`), instead of
/// clearing the selection outright (finding E29).
///
/// Walks up `target`'s parent chain first, skipping any ancestor that is
/// also being deleted (relevant for `delete_nodes`, where a target's ancestor
/// may be another target), and selects the first surviving one. If no
/// ancestor survives (the whole chain up to some root was deleted), falls
/// back to a surviving sibling at the same level -- preferring the previous
/// sibling by order, else the next one.
fn fallback_selection_after_delete(
    before_nodes: &[Arc<Node>],
    deleted: &HashSet<String>,
    target: &Node,
) -> Option<String> {
    let mut parent_id = target.parent_id.clone();
    while let Some(id) = parent_id {
        if !deleted.contains(&id) {
            return Some(id);
        }
        parent_id = before_nodes
            .iter()
            .find(|node| node.id == id)
            .and_then(|node| node.parent_id.clone());
    }

    let mut siblings = before_nodes
        .iter()
        .filter(|node| node.parent_id == target.parent_id && node.id != target.id && !deleted.contains(&node.id))
        .collect::<Vec<_>>();
    siblings.sort_by_key(|node| node.order);
    siblings
        .iter()
        .rfind(|node| node.order < target.order)
        .or_else(|| siblings.iter().find(|node| node.order > target.order))
        .map(|node| node.id.clone())
}
