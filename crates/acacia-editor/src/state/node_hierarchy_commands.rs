use super::command_state::{EditorCommand, SelectionState};
use super::console::ConsoleEntry;
use super::error::DIMENSION_EDGE_RULE;
use super::inspector::DropPosition;
use super::node_placement::DimensionEdgeFraming;
use super::node_validation::validate_node_graph;
use super::{EditorState, EditorStateError, Node, dimension_label};
use std::sync::Arc;

/// Where a reparented node goes among its new siblings, and which of its
/// transforms it keeps.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct ReparentPlacement {
    /// Its index among the new parent's children; `None` puts it last.
    pub(crate) sibling_index: Option<usize>,
    /// Keep its world transform, so it stays where it is in the world,
    /// rather than its local one.
    pub(crate) keep_world: bool,
}

/// Put `node_id`, already under `parent`, at `slot` among `parent`'s
/// children in `nodes`, past the last when `slot` is past it, and number
/// the children's orders from zero.
pub(super) fn place_among_siblings(nodes: &mut [Arc<Node>], node_id: &str, parent: Option<&str>, slot: usize) {
    let mut siblings: Vec<(i32, String)> = nodes
        .iter()
        .filter(|node| node.parent_id.as_deref() == parent && node.id != node_id)
        .map(|node| (node.order, node.id.clone()))
        .collect();
    siblings.sort_by_key(|(order, _)| *order);
    let mut ordered: Vec<String> = siblings.into_iter().map(|(_, id)| id).collect();
    ordered.insert(slot.min(ordered.len()), node_id.to_string());
    for (order, id) in ordered.iter().enumerate() {
        if let Some(node) = nodes.iter_mut().find(|node| node.id == *id).map(Arc::make_mut) {
            node.order = i32::try_from(order).unwrap_or(i32::MAX);
            node.refresh_inspector_fields();
        }
    }
}

impl EditorState {
    /// Move `source_id` to sit before, inside, or after `target_id` in one
    /// undoable command. `Before`/`After` reparent the source to the target's
    /// parent and slot it next to the target; `Inside` makes it the target's
    /// last child. The destination parent's children `order` values are re-packed
    /// contiguously so the slot is exact; the source's former siblings keep their
    /// orders (which may leave a gap, harmless since order is only a sort key).
    /// Structural illegalities (cycles or forbidden parent/child dimension
    /// edges) are returned as errors without mutating, matching
    /// [`Self::reparent_node`]. World documents may contain multiple roots.
    pub fn move_node(
        &mut self,
        source_id: &str,
        target_id: &str,
        position: DropPosition,
    ) -> Result<(), EditorStateError> {
        let Some(source_index) = self.nodes.iter().position(|node| node.id == source_id) else {
            self.push_console_entry(ConsoleEntry::warn(
                format!("Node '{source_id}' no longer exists."),
                "world nodes",
            ));
            return Err(EditorStateError::InvalidNodeId(source_id.to_string()));
        };
        let Some(target) = self.nodes.iter().find(|node| node.id == target_id) else {
            self.push_console_entry(ConsoleEntry::warn(
                format!("Node '{target_id}' no longer exists."),
                "world nodes",
            ));
            return Err(EditorStateError::InvalidNodeId(target_id.to_string()));
        };
        if source_id == target_id {
            return Ok(());
        }

        let new_parent: Option<String> = match position {
            DropPosition::Inside => Some(target_id.to_string()),
            DropPosition::Before | DropPosition::After => target.parent_id.clone(),
        };

        // Reject a forbidden parent/child edge before mutating, through the one
        // shared structural guard. The hierarchy drag-drop path reaches here
        // directly, so it must reject a mixed-kind drop just like `reparent_node`
        // (a 2D node under a 3D parent produces a tree the engine loader rejects
        // on reload). Only the moved node's own edge changes; a move to top level
        // is valid.
        let source_dim = self.nodes[source_index].dimension();
        if let Err(err) = self.check_dimension_edge(
            DimensionEdgeFraming::Reparent { child_id: source_id },
            source_dim,
            new_parent.as_deref(),
        ) {
            let parent_dim = new_parent
                .as_deref()
                .map(|id| self.node_dimension_for_id(id))
                .unwrap_or(source_dim);
            self.push_console_entry(ConsoleEntry::warn(
                format!(
                    "Cannot reparent {} node '{}' under {} node '{}': {DIMENSION_EDGE_RULE}.",
                    dimension_label(source_dim),
                    self.nodes[source_index].label_for_status(),
                    dimension_label(parent_dim),
                    new_parent.as_deref().unwrap_or_default(),
                ),
                "world nodes",
            ));
            return Err(err);
        }

        // The new parent's children, excluding the source, in their current order.
        let mut siblings = self
            .nodes
            .iter()
            .filter(|node| node.parent_id.as_deref() == new_parent.as_deref() && node.id != source_id)
            .map(|node| (node.order, node.id.clone()))
            .collect::<Vec<_>>();
        siblings.sort_by_key(|(order, _)| *order);
        let mut ordered_ids = siblings.into_iter().map(|(_, id)| id).collect::<Vec<_>>();

        let insert_at = match position {
            DropPosition::Inside => ordered_ids.len(),
            DropPosition::Before => ordered_ids
                .iter()
                .position(|id| id == target_id)
                .unwrap_or(ordered_ids.len()),
            DropPosition::After => ordered_ids
                .iter()
                .position(|id| id == target_id)
                .map(|index| index + 1)
                .unwrap_or(ordered_ids.len()),
        }
        .min(ordered_ids.len());
        ordered_ids.insert(insert_at, source_id.to_string());

        let source_name = self.nodes[source_index].label_for_status();
        let mut after = self.current_world_state();
        if let Some(node) = after
            .nodes
            .iter_mut()
            .find(|node| node.id == source_id)
            .map(Arc::make_mut)
        {
            node.parent_id = new_parent.clone();
        }
        for (order, ordered_id) in ordered_ids.iter().enumerate() {
            if let Some(node) = after
                .nodes
                .iter_mut()
                .find(|node| node.id == *ordered_id)
                .map(Arc::make_mut)
            {
                node.order = i32::try_from(order).unwrap_or(i32::MAX);
                node.refresh_inspector_fields();
            }
        }
        validate_node_graph(&after.nodes)?;
        if after.nodes == self.nodes {
            return Ok(());
        }
        after.selection = SelectionState::node(source_id.to_string());
        after.viewport_status = format!("Moved node: {source_name}");

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Move {source_name}"),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    pub fn reparent_node(&mut self, child_id: &str, new_parent_id: Option<&str>) -> Result<(), EditorStateError> {
        self.reparent_node_placed(child_id, new_parent_id, ReparentPlacement::default())
    }

    /// Reparent `child_id` under `new_parent_id` in one undoable command, at
    /// `placement`'s sibling index or after the new siblings, keeping its
    /// world transform when `placement` asks to and its local one otherwise.
    pub(crate) fn reparent_node_placed(
        &mut self,
        child_id: &str,
        new_parent_id: Option<&str>,
        placement: ReparentPlacement,
    ) -> Result<(), EditorStateError> {
        let Some(index) = self.nodes.iter().position(|node| node.id == child_id) else {
            self.push_console_entry(ConsoleEntry::warn(
                format!("Node '{child_id}' no longer exists."),
                "world nodes",
            ));
            return Err(EditorStateError::InvalidNodeId(child_id.to_string()));
        };

        if let Some(new_parent_id) = new_parent_id
            && !self.nodes.iter().any(|node| node.id == new_parent_id)
        {
            self.push_console_entry(ConsoleEntry::warn(
                format!("Parent node '{new_parent_id}' no longer exists."),
                "world nodes",
            ));
            return Err(EditorStateError::InvalidParentNodeId(new_parent_id.to_string()));
        }

        if self.nodes[index].parent_id.as_deref() == new_parent_id && placement.sibling_index.is_none() {
            return Ok(());
        }

        // Reject a forbidden parent/child edge before mutating, through the one
        // shared structural guard. Only the moved node's own edge changes, so
        // checking the moved node against the new parent is sufficient; moving to
        // top level (no parent) is always valid.
        let child_dim = self.nodes[index].dimension();
        if let Err(err) =
            self.check_dimension_edge(DimensionEdgeFraming::Reparent { child_id }, child_dim, new_parent_id)
        {
            let parent_dim = new_parent_id
                .map(|id| self.node_dimension_for_id(id))
                .unwrap_or(child_dim);
            self.push_console_entry(ConsoleEntry::warn(
                format!(
                    "Cannot reparent {} node '{}' under {} node '{}': {DIMENSION_EDGE_RULE}.",
                    dimension_label(child_dim),
                    self.nodes[index].label_for_status(),
                    dimension_label(parent_dim),
                    new_parent_id.unwrap_or_default(),
                ),
                "world nodes",
            ));
            return Err(err);
        }

        let child_name = self.nodes[index].label_for_status();

        let mut after = self.current_world_state();
        if placement.keep_world {
            self.keep_world_transform(&mut after.nodes, child_id, new_parent_id)?;
        }
        Arc::make_mut(&mut after.nodes[index]).parent_id = new_parent_id.map(str::to_string);
        match placement.sibling_index {
            None => Arc::make_mut(&mut after.nodes[index]).order = self.next_sibling_order(new_parent_id),
            Some(slot) => place_among_siblings(&mut after.nodes, child_id, new_parent_id, slot),
        }
        Arc::make_mut(&mut after.nodes[index]).refresh_inspector_fields();
        validate_node_graph(&after.nodes)?;
        if after.nodes == self.nodes {
            return Ok(());
        }
        after.viewport_status = format!("Reparented node: {child_name}");

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Reparent {child_name}"),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    pub fn reorder_node(&mut self, node_id: &str, sibling_index: i32) -> Result<(), EditorStateError> {
        let Some(index) = self.nodes.iter().position(|node| node.id == node_id) else {
            self.push_console_entry(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "world nodes",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };
        let parent_id = self.nodes[index].parent_id.clone();
        let node_name = self.nodes[index].label_for_status();
        let mut sibling_ids = self
            .nodes
            .iter()
            .filter(|node| node.parent_id == parent_id && node.id != node_id)
            .map(|node| (node.order, node.id.clone()))
            .collect::<Vec<_>>();
        sibling_ids.sort_by_key(|(order, _)| *order);

        let insert_at = usize::try_from(sibling_index.max(0))
            .unwrap_or_default()
            .min(sibling_ids.len());
        let mut ordered_ids = sibling_ids.into_iter().map(|(_, id)| id).collect::<Vec<_>>();
        ordered_ids.insert(insert_at, node_id.to_string());

        let mut after = self.current_world_state();
        for (order, ordered_id) in ordered_ids.iter().enumerate() {
            if let Some(node) = after
                .nodes
                .iter_mut()
                .find(|node| node.id == *ordered_id)
                .map(Arc::make_mut)
            {
                node.order = i32::try_from(order).unwrap_or(i32::MAX);
                node.refresh_inspector_fields();
            }
        }
        validate_node_graph(&after.nodes)?;
        if after.nodes == self.nodes {
            return Ok(());
        }
        after.selection = SelectionState::node(node_id.to_string());
        after.viewport_status = format!("Reordered node: {node_name}");

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Reorder {node_name}"),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }
}
