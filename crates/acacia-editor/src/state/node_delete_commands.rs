use std::collections::HashSet;

use super::command_state::{EditorCommand, SelectionState};
use super::console::ConsoleEntry;
use super::{EditorState, EditorStateError};

impl EditorState {
    pub fn delete_selected_node(&mut self) {
        if self.selected_node_id.is_empty() {
            self.console_entries.push(ConsoleEntry::warn(
                "Select a node before deleting.",
                "world nodes",
            ));
            return;
        }

        let Some(node) = self
            .nodes
            .iter()
            .find(|node| node.id == self.selected_node_id)
            .cloned()
        else {
            self.console_entries.push(ConsoleEntry::warn(
                "Selected node no longer exists.",
                "world nodes",
            ));
            return;
        };

        if node.parent_id.is_none() && self.root_node_ids().len() == 1 {
            self.console_entries.push(ConsoleEntry::warn(
                "Root node cannot be deleted.",
                "world nodes",
            ));
            return;
        }

        let deleted_ids = self.descendant_ids(&node.id);
        let after_nodes = self
            .nodes
            .iter()
            .filter(|candidate| !deleted_ids.iter().any(|id| id == &candidate.id))
            .cloned()
            .collect::<Vec<_>>();

        let mut after = self.current_world_state();
        after.nodes = after_nodes;
        after.selection = SelectionState::empty();
        after.viewport_status = format!("Deleted node: {}", node.name);

        self.execute_command(EditorCommand::World {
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
            if self.nodes.iter().any(|node| node.id == *id)
                && !targets.iter().any(|existing| existing == *id)
            {
                targets.push((*id).to_string());
            }
        }
        if targets.is_empty() {
            self.console_entries.push(ConsoleEntry::warn(
                "Select a node before deleting.",
                "world nodes",
            ));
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
            self.console_entries.push(ConsoleEntry::warn(
                "Cannot delete every root node.",
                "world nodes",
            ));
            return Ok(());
        }

        let (label, status) = if targets.len() == 1 {
            let name = self
                .nodes
                .iter()
                .find(|node| node.id == targets[0])
                .map(|node| node.name.clone())
                .unwrap_or_default();
            (
                format!("Delete node {name}"),
                format!("Deleted node: {name}"),
            )
        } else {
            let count = targets.len();
            (
                format!("Delete {count} nodes"),
                format!("Deleted {count} nodes"),
            )
        };

        let mut after = self.current_world_state();
        after.nodes = after_nodes;
        after.selection = SelectionState::empty();
        after.viewport_status = status;

        self.execute_command(EditorCommand::World {
            label,
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }
}
