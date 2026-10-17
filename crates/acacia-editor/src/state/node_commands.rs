use std::collections::HashMap;

use uuid::Uuid;

use super::command_state::{EditorCommand, SelectionState, WorldState};
use super::component_tables::{node_components_active, normalize_active_components};
use super::console::ConsoleEntry;
use super::node_graph_state::{next_duplicate_node_name_in, next_sibling_order_in};
use super::node_instance_overrides::{
    prune_overrides, remove_override_owner, set_override_owner_removed, set_override_owner_table,
    v1_override_delta,
};
use super::node_placement::{DimensionEdgeFraming, NewNodeParent};
use super::node_validation::{
    transform_2d_from_transform_3d, validate_node_name, validate_node_transform,
};
use super::{EditorState, EditorStateError, Node, NodeDimension, DISABLED_COMPONENT_KEY};

impl EditorState {
    pub fn create_node(&mut self) {
        let _ = self.create_node_with_options(
            None,
            NewNodeParent::SelectionOrTopLevel,
            None,
            NodeDimension::D3,
        );
    }

    /// Create a world node under the requested `parent`, pinning its kind with
    /// `dimension`.
    ///
    /// `parent` makes the attach point explicit: [`NewNodeParent::TopLevel`]
    /// always lands at the file root (the deterministic headless-protocol
    /// default), [`NewNodeParent::Under`] nests under a specific node, and
    /// [`NewNodeParent::SelectionOrTopLevel`] reproduces the GUI's
    /// create-under-the-current-selection behavior, moving up to the nearest
    /// ancestor that accepts the kind. Only the selection-aware variant
    /// consults the editor selection.
    ///
    /// The dimension creates the node with exactly that kind and routes the
    /// optional transform accordingly: a 3D node keeps the 3D transform, a 2D
    /// node maps it onto `transform_2d`, and a general node has no transform of
    /// any kind -- passing a transform for a general node is a caller error
    /// ([`EditorStateError::GeneralNodeTransform`]). The shared structural guard
    /// (`Self::check_dimension_edge`) validates the parent edge, so an illegal
    /// placement (e.g. an explicit 3D child under a 2D parent) is a clean
    /// command error rather than a silently broken edge.
    pub fn create_node_with_options(
        &mut self,
        name: Option<&str>,
        parent: NewNodeParent<'_>,
        transform: Option<([f32; 3], [f32; 4], [f32; 3])>,
        dimension: NodeDimension,
    ) -> Result<String, EditorStateError> {
        if self.world_document.is_none() {
            self.console_entries.push(ConsoleEntry::warn(
                "Open a world before creating nodes.",
                "world nodes",
            ));
            return Err(EditorStateError::NoWorldDocument);
        }

        let mut after_nodes = self.nodes.clone();
        let parent_id = self.resolve_new_node_parent(parent, dimension)?;
        let order = self.next_sibling_order(parent_id.as_deref());
        let node_id = Uuid::new_v4().to_string();
        let node_name = name
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| self.next_node_name("Node"));
        validate_node_name(&node_id, &node_name)?;
        let (position, rotation, scale) =
            transform.unwrap_or(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0]));
        let node_dim = dimension;
        // A general node has no transform of any kind; an explicit transform for
        // one is a caller error rather than a silent drop (spec: placement of a
        // thing with no transform is a caller error).
        if node_dim == NodeDimension::General && transform.is_some() {
            return Err(EditorStateError::GeneralNodeTransform);
        }
        let mut node = Node::new_with_dimension(node_id.clone(), node_name.clone(), node_dim)
            .with_parent_id(parent_id)
            .with_order(order)
            .with_transform(position, rotation, scale);
        // A 2D node maps the optional 3D transform argument onto the `transform_2d`
        // table so explicit transforms still land (the same projection the
        // inherit-2D path used); the 3D fields stay at identity and are ignored.
        if node_dim == NodeDimension::D2 {
            node =
                node.with_transform_2d(transform_2d_from_transform_3d(position, rotation, scale));
        }
        // This is the one rule source that rejects an illegal placement (e.g.
        // an explicit 3D child under a 2D parent) as a clean command error.
        self.check_dimension_edge(
            DimensionEdgeFraming::Create,
            node.dimension(),
            node.parent_id.as_deref(),
        )?;
        validate_node_transform(&node)?;
        after_nodes.push(node);

        let mut after = self.current_world_state();
        after.nodes = after_nodes;
        after.selection = SelectionState::node(node_id);
        after.viewport_status = format!("Created node: {node_name}");

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Create node {node_name}"),
            before: self.current_world_state(),
            after,
        });
        Ok(self.selected_node_id.clone())
    }

    pub fn duplicate_selected_node(&mut self) {
        let id = self.selected_node_id.clone();
        let _ = self.duplicate_nodes(&[id.as_str()]);
    }

    /// Duplicate every subtree in `ids` (deep-copying each subtree with fresh
    /// ids) in one undoable command, returning the new root ids in creation
    /// order (empty when nothing was duplicated). Used by the hierarchy panel's
    /// multi-selection duplicate, and by [`Self::duplicate_selected_node`] with
    /// a single id.
    ///
    /// Mirrors [`Self::delete_nodes`]' batching: unknown ids are skipped,
    /// duplicates collapse, and a selected node whose ancestor is also selected
    /// is dropped -- the ancestor's copy already reproduces its subtree, so it
    /// is copied once, not twice (the duplicate analogue of `delete_nodes`
    /// unioning overlapping subtrees). Each surviving root is deep-copied as a
    /// sibling of its source with the same naming, insertion, and id-remapping
    /// as the single-node path used to have, and the new roots become the
    /// selection (the last one active, matching the single path's "select the
    /// copy").
    pub fn duplicate_nodes(&mut self, ids: &[&str]) -> Vec<String> {
        // Keep known ids in first-seen order, collapsing duplicates.
        let mut selected: Vec<String> = Vec::new();
        for id in ids {
            if self.nodes.iter().any(|node| node.id == *id)
                && !selected.iter().any(|existing| existing == *id)
            {
                selected.push((*id).to_string());
            }
        }
        // Collapse to subtree roots: drop any id whose ancestor is also
        // selected, so an overlapping selection duplicates each subtree once.
        let roots: Vec<String> = selected
            .iter()
            .filter(|id| !self.has_selected_ancestor(id, &selected))
            .cloned()
            .collect();
        if roots.is_empty() {
            self.console_entries.push(ConsoleEntry::warn(
                "Select a node before duplicating.",
                "world nodes",
            ));
            return Vec::new();
        }

        // Build the copies against a working set seeded from the current nodes,
        // so each copy's name and sibling order account for the copies already
        // added earlier in this batch.
        let mut working = self.nodes.clone();
        let mut created: Vec<DuplicatedRoot> = Vec::new();
        for source_id in &roots {
            let source_name = self
                .nodes
                .iter()
                .find(|node| &node.id == source_id)
                .map(|node| node.name.clone())
                .unwrap_or_default();
            if let Some((new_id, copy_name)) = self.duplicate_subtree_into(&mut working, source_id)
            {
                created.push(DuplicatedRoot {
                    new_id,
                    source_name,
                    copy_name,
                });
            }
        }
        if created.is_empty() {
            return Vec::new();
        }

        let (label, status) = if created.len() == 1 {
            let only = &created[0];
            (
                format!("Duplicate node {}", only.source_name),
                format!("Duplicated node: {}", only.copy_name),
            )
        } else {
            let count = created.len();
            (
                format!("Duplicate {count} nodes"),
                format!("Duplicated {count} nodes"),
            )
        };

        let created_ids: Vec<String> = created.into_iter().map(|root| root.new_id).collect();
        let active = created_ids.last().cloned().unwrap_or_default();
        let mut after = self.current_world_state();
        after.nodes = working;
        after.selection = SelectionState::node(active);
        after.viewport_status = status;

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label,
            before: self.current_world_state(),
            after,
        });

        // The World command's apply collapsed the multi-selection set down to the
        // active node; widen it to hold every fresh copy root (the last copy stays
        // active, matching the single-node path's "select the copy"). This is what
        // the hierarchy panel highlights and what a follow-up Duplicate/Delete
        // acts on, the same way `select_nodes` widens after its active select, and
        // it preserves the invariant that the active node is a member of the set.
        self.selected_node_ids = created_ids.clone();

        created_ids
    }

    /// Deep-copy the subtree rooted at `source_id` as a sibling of its source,
    /// appending the fresh copies to `working`. Names and sibling orders resolve
    /// against `working` (the originals plus any copies added earlier in this
    /// batch), so duplicating several nodes at once keeps every copy's name
    /// unique and orders each copy root after the prior ones. Returns the new
    /// root's `(id, name)`, or `None` when `source_id` is unknown or the copied
    /// root would break a dimension edge (warned to the console, exactly as the
    /// single-node path did).
    fn duplicate_subtree_into(
        &mut self,
        working: &mut Vec<Node>,
        source_id: &str,
    ) -> Option<(String, String)> {
        let source = self
            .nodes
            .iter()
            .find(|node| node.id == source_id)
            .cloned()?;

        let subtree_ids = self.descendant_ids(&source.id);
        let subtree_nodes = self
            .nodes
            .iter()
            .filter(|node| subtree_ids.iter().any(|id| id == &node.id))
            .cloned()
            .collect::<Vec<_>>();
        let id_map = subtree_nodes
            .iter()
            .map(|node| (node.id.clone(), Uuid::new_v4().to_string()))
            .collect::<HashMap<_, _>>();
        // The duplicate is always a SIBLING of the source (same parent_id,
        // including `None` for a file root, which yields a second top-level
        // root) -- never a child of it. Nesting a root's duplicate under the
        // original would silently compound the original's transform onto the
        // duplicate's local one, and every other multi-root-tolerant path
        // (bare create-without-selection, node-asset instantiate) already
        // accepts multiple roots, so this is not a new invariant.
        let duplicate_parent_id = source.parent_id.clone();

        // The duplicate root inherits the source's kind and attaches alongside
        // it (same parent, same kind by construction), but route it through
        // the one shared guard so duplication can never introduce an invalid
        // edge if the surrounding rules ever change.
        if let Err(err) = self.check_dimension_edge(
            DimensionEdgeFraming::Reparent {
                child_id: &source.id,
            },
            source.dimension(),
            duplicate_parent_id.as_deref(),
        ) {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Cannot duplicate node '{}': {err}", source.name),
                "world nodes",
            ));
            return None;
        }

        let mut duplicate_root_id = String::new();
        let mut duplicate_root_name = String::new();
        for source_node in subtree_nodes {
            let mut duplicate = source_node.clone();
            duplicate.id = id_map
                .get(&source_node.id)
                .cloned()
                .unwrap_or_else(|| Uuid::new_v4().to_string());
            if source_node.id == source.id {
                duplicate.name = next_duplicate_node_name_in(working, &source.name);
                duplicate.parent_id = duplicate_parent_id.clone();
                duplicate.order = next_sibling_order_in(working, duplicate.parent_id.as_deref());
                duplicate_root_id = duplicate.id.clone();
                duplicate_root_name = duplicate.name.clone();
            } else {
                duplicate.parent_id = source_node
                    .parent_id
                    .as_ref()
                    .and_then(|parent_id| id_map.get(parent_id).cloned());
            }
            duplicate.refresh_inspector_fields();
            working.push(duplicate);
        }
        Some((duplicate_root_id, duplicate_root_name))
    }

    /// Whether any ancestor of `id` is present in `selected`. Used to collapse a
    /// multi-selection down to its subtree roots before duplicating.
    fn has_selected_ancestor(&self, id: &str, selected: &[String]) -> bool {
        let mut parent = self
            .nodes
            .iter()
            .find(|node| node.id == id)
            .and_then(|node| node.parent_id.clone());
        while let Some(parent_id) = parent {
            if selected.iter().any(|sel| sel == &parent_id) {
                return true;
            }
            parent = self
                .nodes
                .iter()
                .find(|node| node.id == parent_id)
                .and_then(|node| node.parent_id.clone());
        }
        false
    }

    pub fn rename_selected_node(&mut self, name: &str) -> Result<(), EditorStateError> {
        if self.selected_node_id.is_empty() {
            self.console_entries.push(ConsoleEntry::warn(
                "Select a node before renaming.",
                "inspector",
            ));
            return Err(EditorStateError::NoSelectedNode);
        }
        let node_id = self.selected_node_id.clone();
        self.rename_node(&node_id, name)
    }

    pub fn rename_node(&mut self, node_id: &str, name: &str) -> Result<(), EditorStateError> {
        let name = name.trim();
        let Some(index) = self.nodes.iter().position(|node| node.id == node_id) else {
            self.console_entries.push(ConsoleEntry::warn(
                format!("Node '{node_id}' no longer exists."),
                "inspector",
            ));
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };

        if self.nodes[index].name == name {
            return Ok(());
        }

        validate_node_name(node_id, name)?;

        let old_name = self.nodes[index].name.clone();
        let mut after = self.current_world_state();
        after.nodes[index].name = name.to_string();
        after.nodes[index].refresh_inspector_fields();
        after.viewport_status = format!("Renamed node: {name}");

        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Rename node {old_name}"),
            before: self.current_world_state(),
            after,
        });
        Ok(())
    }

    pub fn set_node_active(&mut self, node_id: &str, active: bool) -> Result<(), EditorStateError> {
        if self.expansion.contains_key(node_id) {
            return self.set_instance_node_active(node_id, active);
        }
        let Some(index) = self.nodes.iter().position(|node| node.id == node_id) else {
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        };
        if self.nodes[index].active == active {
            return Ok(());
        }

        let mut next_node = self.nodes[index].clone();
        next_node.active = active;
        normalize_active_components(&mut next_node.components, active);
        next_node.refresh_inspector_fields();

        let label_name = self.nodes[index].label_for_status();
        let mut after = self.current_world_state();
        after.nodes[index] = next_node;
        self.commit_node_active(&label_name, active, after);
        Ok(())
    }

    /// An instance root or member is expanded from its source, so its active
    /// state is an override on that source node: the `Disabled` marker added,
    /// or structurally removed, against the source's own state.
    fn set_instance_node_active(
        &mut self,
        node_id: &str,
        active: bool,
    ) -> Result<(), EditorStateError> {
        let node = self
            .expanded_nodes
            .iter()
            .find(|node| node.id == node_id)
            .ok_or_else(|| EditorStateError::InvalidNodeId(node_id.to_string()))?;
        if node.active == active {
            return Ok(());
        }
        let label_name = node.label_for_status();
        let meta = &self.expansion[node_id];
        let (root, key) = (meta.instance_root_id.clone(), meta.source_node_key.clone());
        let source_active = node_components_active(&meta.source_baseline_components);
        let index = self
            .nodes
            .iter()
            .position(|node| node.id == root)
            .ok_or_else(|| EditorStateError::InvalidNodeId(root.clone()))?;
        let mut overrides = v1_override_delta(self.nodes[index].overrides.as_ref(), &root)?;
        remove_override_owner(&mut overrides, &key, "components", DISABLED_COMPONENT_KEY);
        set_override_owner_removed(
            &mut overrides,
            &key,
            "removed_components",
            DISABLED_COMPONENT_KEY,
            active && !source_active,
        );
        if source_active && !active {
            set_override_owner_table(
                &mut overrides,
                &key,
                "components",
                DISABLED_COMPONENT_KEY,
                acacia_binary::Table::new(),
            );
        }
        prune_overrides(&mut overrides);

        let mut after = self.current_world_state();
        after.nodes[index].overrides = (!overrides.is_empty()).then_some(overrides);
        after.nodes[index].refresh_inspector_fields();
        self.commit_node_active(&label_name, active, after);
        Ok(())
    }

    fn commit_node_active(&mut self, label_name: &str, active: bool, mut after: WorldState) {
        after.viewport_status = format!("Set {label_name} active state to {active}.");
        self.execute_command(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Set {label_name} active state"),
            before: self.current_world_state(),
            after,
        });
    }
}

/// One duplicated subtree root, tracked so `duplicate_nodes` can build a
/// single-vs-batch label/status (`source_name` names the original for the
/// label, `copy_name` names the copy for the status) and return the new ids.
struct DuplicatedRoot {
    new_id: String,
    source_name: String,
    copy_name: String,
}
