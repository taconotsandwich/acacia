use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::Display;

use super::collection::{PooledCopy, ProjectedItem};
use super::interaction::DragState;
use super::{MountedNode, MountedUIInstance};
use crate::popup::UIPopupAnchor;
use crate::systems::UIFocusModality;
use crate::systems::focus::{FocusHandoff, hand_focus};

impl MountedUIInstance {
    /// Close popups and end in-flight interactions owned by `[root .. root + length)`
    /// and any tooltip hints or default summaries belonging to those nodes while
    /// their old identities still resolve.
    pub(super) fn end_item_interactions(&mut self, root: u32, length: u32) {
        let hints: Vec<u32> = (root..root + length)
            .filter_map(|node| self.nodes[node as usize].tooltip_node)
            .collect();
        let default_summaries: Vec<u32> = (root..root + length)
            .filter_map(|node| self.nodes[node as usize].default_summary)
            .collect();
        let holds = |node: u32| {
            (node >= root && node - root < length) || hints.contains(&node) || default_summaries.contains(&node)
        };

        let popups: Vec<_> = self
            .popups
            .iter()
            .filter(|popup| {
                holds(popup.node)
                    || popup.owner.is_some_and(holds)
                    || matches!(popup.anchor, UIPopupAnchor::Element(node) if holds(node))
            })
            .map(|popup| popup.node)
            .collect();
        for popup in popups {
            self.close_popup_tree(popup);
        }

        let restore = self
            .focus_scopes
            .iter()
            .find(|frame| holds(frame.scope))
            .and_then(|frame| frame.restore)
            .filter(|&node| !holds(node));
        if self.focused_node.is_some_and(holds) {
            let logical = self.logical_focus.clone();
            let modality = self.focus_modality;
            // The scope that took focus is going away with the item, so it
            // hands focus back the way closing it would.
            hand_focus(self, restore, UIFocusModality::Programmatic, FocusHandoff::HANDED_BACK);
            if restore.is_none() {
                self.logical_focus = logical;
                self.focus_modality = modality;
            }
        }
        self.focus_scopes.retain(|frame| !holds(frame.scope));
        for frame in &mut self.focus_scopes {
            if frame.restore.is_some_and(holds) {
                frame.restore = None;
            }
        }
        if self.hovered_node.is_some_and(holds) {
            self.hovered_node = None;
        }
        if self.pending_paste.as_ref().is_some_and(|paste| holds(paste.control)) {
            self.pending_paste = None;
        }
        if self.scrollbar_grab.as_ref().is_some_and(|grab| holds(grab.node)) {
            self.scrollbar_grab = None;
        }
        if self.scrollbar_hover.is_some_and(|(node, _)| holds(node)) {
            crate::systems::scroll::bar::hover(self, None);
        }
        if self
            .tooltip_hover
            .is_some_and(|hover| holds(hover.tooltip) || holds(hover.invoker))
        {
            self.tooltip_hover = None;
        }
        if match self.drag {
            DragState::Resting => false,
            DragState::Pressed { source, .. } => holds(source),
            DragState::Dragging { source, target, .. } => holds(source) || target.is_some_and(holds),
        } {
            self.drag = DragState::Resting;
        }
        if self.typed_field.as_ref().is_some_and(|typed| holds(typed.control)) {
            self.typed_field = None;
        }
        if self
            .focused_field_commit
            .as_ref()
            .is_some_and(|commit| holds(commit.control))
        {
            self.focused_field_commit = None;
        }
        if self
            .pending_field_commit
            .as_ref()
            .is_some_and(|commit| holds(commit.control))
        {
            self.pending_field_commit = None;
        }
        if self
            .slider_drag_commit
            .as_ref()
            .is_some_and(|commit| holds(commit.control))
        {
            self.slider_drag_commit = None;
        }
        self.pending_selections.retain(|pending| !holds(pending.element));
        self.pending_text_selections.retain(|pending| !holds(pending.control));
        self.pending_details_toggles.retain(|&(details, _)| !holds(details));
        let split_grabs = std::mem::take(&mut self.split_grabs);
        self.split_grabs = split_grabs
            .into_iter()
            .filter(|grab| self.resolve(grab.element).is_ok_and(|node| !holds(node)))
            .collect();
        // The nodes leave the tree, and their listeners with them.
        for node in (root..root + length)
            .chain(hints.iter().copied())
            .chain(default_summaries.iter().copied())
        {
            let element = self.identify(node);
            self.code_listeners.remove_element(element);
        }
        self.forgotten_gesture_nodes.extend(root..root + length);
        self.forgotten_gesture_nodes.extend(hints);
        self.forgotten_gesture_nodes.extend(default_summaries);
    }

    /// Rebind an outgoing copy directly to an incoming record within the same
    /// reconcile call: advance generation, clear bindings and stale per-node
    /// state with `styled = false`, and keep matching shapes and inline contexts.
    pub(super) fn rebind_item(&mut self, item: &mut ProjectedItem) {
        for node in item.root..item.root + item.length {
            self.structural_readers.input_changed(node);
            self.structural_readers.changed_interaction(node);
            self.structural_readers.selection_changed(node);
            self.structural_readers.children_changed(node);
            if self.dom.nodes[node as usize].is_text()
                && let Some(parent) = self.dom.nodes[node as usize].parent
            {
                self.structural_readers.children_changed(parent);
            }
            self.structural_readers.replace(node, Vec::new());
            self.inline_layout.invalidate_inputs(node);
            let taffy_node = self.nodes[node as usize].taffy_node;
            self.generated.remove_owner(&mut self.layout_tree, node, taffy_node);
            let previous = std::mem::replace(&mut self.nodes[node as usize], MountedNode::new());
            let fresh = &mut self.nodes[node as usize];
            fresh.taffy_node = previous.taffy_node;
            fresh.computed_style = previous.computed_style;
            fresh.tooltip_node = previous.tooltip_node;
            fresh.default_summary = previous.default_summary;
            fresh.dirty = DirtyFlags::all();
            fresh.visible = true;
            fresh.styled = false;
            self.text_fields.remove(&node);
            self.wheel_boxes.remove(&node);
            self.pending_scroll_motions
                .push(crate::systems::scroll::wheel::PendingScrollMotion::Stop { node });
            self.compositor_opacity.remove(&node);
            self.geometry_cache.remove(node);
            self.placements.invalidate(node);
            self.parts.clear_node(node);
            if let Some(hint) = previous.tooltip_node {
                let hint_taffy = self.nodes[hint as usize].taffy_node;
                self.generated.remove_owner(&mut self.layout_tree, hint, hint_taffy);
                self.inline_layout.invalidate_inputs(hint);
                let prev_hint = std::mem::replace(&mut self.nodes[hint as usize], MountedNode::new());
                let fresh_hint = &mut self.nodes[hint as usize];
                fresh_hint.taffy_node = prev_hint.taffy_node;
                fresh_hint.tooltip_owner = Some(node);
                fresh_hint.visible = false;
                fresh_hint.styled = false;
                fresh_hint.dirty = DirtyFlags::all();
                self.geometry_cache.remove(hint);
                self.placements.invalidate(hint);
                self.parts.clear_node(hint);
            }
            if let Some(summary) = previous.default_summary {
                let summary_taffy = self.nodes[summary as usize].taffy_node;
                self.generated
                    .remove_owner(&mut self.layout_tree, summary, summary_taffy);
                self.inline_layout.invalidate_inputs(summary);
                let prev_summary = std::mem::replace(&mut self.nodes[summary as usize], MountedNode::new());
                let fresh_summary = &mut self.nodes[summary as usize];
                fresh_summary.taffy_node = prev_summary.taffy_node;
                fresh_summary.default_summary_owner = Some(node);
                fresh_summary.text = Some(super::default_summary::DEFAULT_SUMMARY_TEXT.to_owned());
                fresh_summary.visible = true;
                fresh_summary.styled = false;
                fresh_summary.dirty = DirtyFlags::all();
                self.geometry_cache.remove(summary);
                self.placements.invalidate(summary);
                self.parts.clear_node(summary);
            }
            if crate::systems::controls::select::is_select(self.view(), node) {
                crate::systems::controls::select::initialize_one(self, node);
            }
            crate::systems::controls::picker::initialize_one(self, node);
            self.refresh_svg_shape_path(node);
            self.sync_tooltip_node(node);
            self.sync_default_summary(node);
        }
        self.text_changed(item.root);
        item.bound.fill(None);
        item.generation = item
            .generation
            .checked_add(1)
            .expect("UI identity generation exhausted");
        self.max_generation = self.max_generation.max(item.generation);
    }

    /// Release an attached copy into an opaque [`PooledCopy`]: detach root and
    /// tooltip hints, clear liveness bits, advance generation, drop derived
    /// state by owner, and reset payload defaults while keeping ordinary layout
    /// handles stamped with the current scaffold epoch.
    pub(super) fn release_item(&mut self, view: usize, template: u32, item: ProjectedItem) -> PooledCopy {
        let root = item.root;
        let length = item.length;
        let hints: Vec<(u32, u32)> = (root..root + length)
            .filter_map(|owner| self.nodes[owner as usize].tooltip_node.map(|hint| (owner, hint)))
            .collect();
        let default_summaries: Vec<(u32, u32)> = (root..root + length)
            .filter_map(|owner| {
                self.nodes[owner as usize]
                    .default_summary
                    .map(|summary| (owner, summary))
            })
            .collect();

        // Detach the copy root from its view container.
        if let Some(parent) = self.dom.nodes[root as usize].parent {
            self.dom.nodes[parent as usize].children.retain(|&child| child != root);
            self.structural_readers.parent_changed(root);
            self.structural_readers.children_changed(parent);
            self.text_changed(parent);
        }
        super::live::set_parent(&mut self.dom.nodes, root, None);

        // Detach any internal tooltip hints owned by nodes in this copy.
        let doc_root = self.dom.root;
        let mut detached_hints = false;
        for &(_, hint) in &hints {
            if self.dom.nodes[hint as usize].parent.is_some() {
                self.dom.nodes[doc_root as usize]
                    .children
                    .retain(|&child| child != hint);
                self.structural_readers.parent_changed(hint);
                detached_hints = true;
            }
            super::live::set_parent(&mut self.dom.nodes, hint, None);
        }
        for &(owner, summary) in &default_summaries {
            self.dom.nodes[owner as usize]
                .children
                .retain(|&child| child != summary);
            super::live::set_parent(&mut self.dom.nodes, summary, None);
        }
        if detached_hints && self.nodes[doc_root as usize].taffy_node.is_some() {
            self.queue_layout_subtree(doc_root);
        }

        // Park the copy's slots, tooltip hints, and default summaries in the liveness bitset.
        self.live.set_range(root, length, false);
        for &(_, hint) in &hints {
            self.live.set(hint, false);
        }
        for &(_, summary) in &default_summaries {
            self.live.set(summary, false);
        }

        // Clear ordinary taffy children before removing derived generated boxes
        // and anonymous inline context nodes from the layout tree.
        for node in root..root + length {
            if let Some(taffy_id) = self.nodes[node as usize].taffy_node {
                self.layout_tree.set_children(taffy_id, &[]);
                self.generated.remove_owner(&mut self.layout_tree, node, Some(taffy_id));
            } else {
                self.generated.remove_owner(&mut self.layout_tree, node, None);
            }
        }
        for &(_, hint) in &hints {
            let hint_taffy = self.nodes[hint as usize].taffy_node;
            if let Some(taffy_id) = hint_taffy {
                self.layout_tree.set_children(taffy_id, &[]);
            }
            self.generated.remove_owner(&mut self.layout_tree, hint, hint_taffy);
        }
        for &(_, summary) in &default_summaries {
            let summary_taffy = self.nodes[summary as usize].taffy_node;
            if let Some(taffy_id) = summary_taffy {
                self.layout_tree.set_children(taffy_id, &[]);
            }
            self.generated
                .remove_owner(&mut self.layout_tree, summary, summary_taffy);
        }

        let holds_all = |node: u32| {
            (node >= root && node - root < length)
                || hints.iter().any(|&(_, hint)| hint == node)
                || default_summaries.iter().any(|&(_, summary)| summary == node)
        };
        self.drop_inline_nodes(holds_all);
        self.measure_cache.retain(|key, _| !holds_all(key.node_index));

        for node in root..root + length {
            self.park_node_slot(node);
        }
        for &(_, hint) in &hints {
            self.park_node_slot(hint);
        }
        for &(_, summary) in &default_summaries {
            self.park_node_slot(summary);
        }

        let generation = item
            .generation
            .checked_add(1)
            .expect("UI identity generation exhausted");
        self.max_generation = self.max_generation.max(generation);

        PooledCopy {
            mount: self.slot_base,
            view,
            template,
            root,
            length,
            generation,
            scaffold_epoch: self.scaffold_epoch,
            hints,
            default_summaries,
        }
    }

    fn park_node_slot(&mut self, node: u32) {
        self.structural_readers.input_changed(node);
        self.structural_readers.changed_interaction(node);
        self.structural_readers.selection_changed(node);
        self.structural_readers.children_changed(node);
        self.structural_readers.replace(node, Vec::new());
        self.pending_layout_structure.remove(&node);
        self.placements.evict(node);
        self.shaped_text.remove(&node);
        self.shaped_text_keys.remove(&node);
        self.shaped_text_atlas_keys.remove(&node);
        self.geometry_cache.remove(node);
        self.text_fields.remove(&node);
        self.wheel_boxes.remove(&node);
        self.pending_scroll_motions
            .push(crate::systems::scroll::wheel::PendingScrollMotion::Stop { node });
        self.compositor_opacity.remove(&node);
        self.parts.clear_node(node);

        let previous = std::mem::replace(&mut self.nodes[node as usize], MountedNode::new());
        let parked = &mut self.nodes[node as usize];
        parked.taffy_node = previous.taffy_node;
        parked.visible = false;
        parked.styled = false;
        parked.dirty = DirtyFlags::empty();
        parked.computed_style.display = Display::None;
    }
}
