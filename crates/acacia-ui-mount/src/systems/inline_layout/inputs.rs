use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_style::ComputedStyle;

use crate::canvas_state::InlineLayoutState;
use crate::ecs_dom::{UITreeView, UIWorldViews, ui_parent};
use crate::mounted::MountedUIInstance;

impl InlineLayoutState {
    pub(crate) fn invalidate_inputs(&mut self, node: Entity) {
        let roots = [
            Some(node),
            self.managed_by.get(&node).copied(),
            self.box_owner.get(&node).copied(),
        ];
        for (index, root) in roots.into_iter().enumerate() {
            let Some(root) = root else { continue };
            if roots[..index].contains(&Some(root)) {
                continue;
            }
            if let Some(context) = self.contexts.get_mut(&root) {
                context.input_revision = context
                    .input_revision
                    .checked_add(1)
                    .expect("inline input revision exhausted");
                self.relayout.insert(root);
            }
        }
    }
}

pub(super) fn refresh_order(world: &World, state: &mut MountedUIInstance) {
    if state.inline_layout.pending_order.is_empty() {
        return;
    }
    let views = UIWorldViews::new(world);
    let view = views.tree_parts(
        state.root(),
        &state.visual_order,
        &state.popups,
        &state.font_metrics,
        state.device_ratio,
    );
    let pending = std::mem::take(&mut state.inline_layout.pending_order);
    let mut roots = std::mem::take(&mut state.inline_layout.order);
    if roots.is_empty() {
        roots.extend(state.inline_layout.contexts.keys().copied());
        for &root in &roots {
            let depth = super::node_depth(view, root);
            state.inline_layout.contexts.get_mut(&root).unwrap().depth = depth;
        }
        roots.sort_unstable_by_key(|root| (std::cmp::Reverse(state.inline_layout.contexts[root].depth), *root));
    } else {
        roots.retain(|root| !pending.contains(root));
        for root in pending {
            if !state.inline_layout.contexts.contains_key(&root) {
                continue;
            }
            let depth = super::node_depth(view, root);
            state.inline_layout.contexts.get_mut(&root).unwrap().depth = depth;
            let key = (std::cmp::Reverse(depth), root);
            let position = roots
                .binary_search_by_key(&key, |root| {
                    (std::cmp::Reverse(state.inline_layout.contexts[root].depth), *root)
                })
                .unwrap_err();
            roots.insert(position, root);
        }
    }
    state.inline_layout.order = roots;
}

pub(crate) fn style_changed(world: &World, state: &mut MountedUIInstance, node: Entity, old: &ComputedStyle) {
    let new = state.style(world, node);
    let text_changed = old.font_family != new.font_family
        || old.font_size != new.font_size
        || old.font_weight != new.font_weight
        || old.font_style != new.font_style
        || old.line_height != new.line_height
        || old.letter_spacing != new.letter_spacing
        || old.word_spacing != new.word_spacing
        || old.white_space != new.white_space
        || old.text_transform != new.text_transform
        || old.overflow_wrap != new.overflow_wrap
        || old.word_break != new.word_break
        || old.direction != new.direction
        || old.unicode_bidi != new.unicode_bidi
        || old.text_overflow != new.text_overflow
        || old.overflow().x != new.overflow().x
        || old.text_align != new.text_align
        || old.text_indent != new.text_indent
        || old.text_underline_offset != new.text_underline_offset
        || old.vertical_align != new.vertical_align;
    let edges_changed = old.margin != new.margin
        || old.padding != new.padding
        || old.border_width != new.border_width
        || old.box_decoration_break != new.box_decoration_break
        || old.box_sizing != new.box_sizing
        || old.position != new.position
        || old.inset != new.inset;
    let box_changed = state.inline_layout.box_owner.contains_key(&node)
        && (old.width != new.width
            || old.height != new.height
            || old.box_sizing != new.box_sizing
            || old.position != new.position
            || old.inset != new.inset
            || old.display != new.display);
    let flow_role_changed = old.display != new.display || old.float != new.float || old.position != new.position;
    if (old.display == acacia_ui_style::Display::Contents) != (new.display == acacia_ui_style::Display::Contents) {
        let views = UIWorldViews::new(world);
        if let Some(owner) = nearest_layout_ancestor(views.tree(state), node) {
            state.pending_layout_structure.insert(owner);
            state.inline_layout.pending_contents_structure = true;
        }
    }
    if text_changed || edges_changed || box_changed || flow_role_changed {
        state.inline_layout.invalidate_inputs(node);
        if flow_role_changed && let Some(parent) = ui_parent(world, state.root(), node) {
            state.inline_layout.invalidate_inputs(parent);
        }
    }
}

pub(super) fn nearest_layout_ancestor(view: UITreeView<'_, '_>, mut node: Entity) -> Option<Entity> {
    while let Some(parent) = view.parent(node) {
        if view.style(parent).display != acacia_ui_style::Display::Contents {
            return Some(parent);
        }
        node = parent;
    }
    None
}
