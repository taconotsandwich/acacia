use super::collection::ProjectedItem;
use super::interaction::DragState;
use super::{MountedNode, MountedUiInstance};
use crate::popup::UiPopupAnchor;
use crate::systems::UiFocusModality;
use crate::systems::focus::{FocusHandoff, hand_focus};

impl MountedUiInstance {
    pub(super) fn release_item(&mut self, item: &mut ProjectedItem) {
        let holds = |node| item.holds(node);
        let popups: Vec<_> = self
            .popups
            .iter()
            .filter(|popup| {
                holds(popup.node)
                    || popup.owner.is_some_and(holds)
                    || matches!(popup.anchor, UiPopupAnchor::Element(node) if holds(node))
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
            hand_focus(
                self,
                restore,
                UiFocusModality::Programmatic,
                FocusHandoff::HANDED_BACK,
            );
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
        if self
            .pending_paste
            .as_ref()
            .is_some_and(|paste| holds(paste.control))
        {
            self.pending_paste = None;
        }
        if self
            .scrollbar_grab
            .as_ref()
            .is_some_and(|grab| holds(grab.node))
        {
            self.scrollbar_grab = None;
        }
        if self.scrollbar_hover.is_some_and(|(node, _)| holds(node)) {
            crate::systems::scroll::bar::hover(self, None);
        }
        if self.tooltip_hover.is_some_and(|hover| holds(hover.tooltip)) {
            self.tooltip_hover = None;
        }
        if match self.drag {
            DragState::Resting => false,
            DragState::Pressed { source, .. } => holds(source),
            DragState::Dragging { source, target, .. } => {
                holds(source) || target.is_some_and(holds)
            }
        } {
            self.drag = DragState::Resting;
        }
        self.gestures.forget_nodes(holds);
        for node in item.root..item.root + item.length {
            self.structural_readers.input_changed(node);
            self.structural_readers.selection_changed(node);
            self.structural_readers.children_changed(node);
            if self.dom.nodes[node as usize].is_text()
                && let Some(parent) = self.dom.nodes[node as usize].parent
            {
                self.structural_readers.children_changed(parent);
            }
            self.inline_layout.invalidate_inputs(node);
            let previous = std::mem::replace(&mut self.nodes[node as usize], MountedNode::new());
            let fresh = &mut self.nodes[node as usize];
            fresh.taffy_node = previous.taffy_node;
            fresh.computed_style = previous.computed_style;
            fresh.dirty = acacia_ui_layout::DirtyFlags::STYLE_DIRTY
                | acacia_ui_layout::DirtyFlags::PAINT_DIRTY
                | acacia_ui_layout::DirtyFlags::SEMANTICS_DIRTY;
            fresh.visible = false;
            self.text_fields.remove(&node);
            self.transitions.remove(&node);
            self.wheel_boxes.remove(&node);
            self.animations.remove(&node);
            self.compositor_opacity.remove(&node);
        }
        item.bound.fill(None);
        item.generation = item
            .generation
            .checked_add(1)
            .expect("UI identity generation exhausted");
    }
}
