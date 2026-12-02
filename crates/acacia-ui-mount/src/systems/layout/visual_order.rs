//! Deriving the order a canvas's boxes are traversed in.
//!
//! `order` is a sibling relation, so it is derived for the whole instance
//! rather than per dirty node: moving one item moves every sibling around it.
//! The result is written once into [`MountedUiInstance::visual_order`], and
//! layout, paint and hit testing all walk that one traversal.

use crate::mounted::MountedUiInstance;

/// Derive the traversal every box's children are laid out, painted and
/// hit-tested in, and re-attach the layout children of the boxes it moved.
pub(super) fn refresh_visual_order(state: &mut MountedUiInstance) {
    let mut visual = std::mem::take(&mut state.visual_order);
    let mut moved: Vec<u32> = Vec::new();
    for parent in 0..state.node_count() as u32 {
        // A box that hands its children to an anonymous inline formatting
        // context, or that sits inside one, does not own the layout nodes
        // under it: its lines are laid out as fragments, not as ordered items.
        // Reading every child's `order` as zero leaves such a box in source
        // order and drops any traversal it recorded before.
        let owns_children = owns_its_children(state, parent);
        let children = &state.dom.nodes[parent as usize].children;
        let style = &state.nodes[parent as usize].computed_style;
        let changed = visual.record(parent, style, children, |child| {
            if owns_children {
                state.nodes[child as usize].computed_style.order
            } else {
                0
            }
        });
        if changed && owns_children {
            moved.push(parent);
        }
    }

    for parent in moved {
        let Some(taffy_parent) = state.nodes[parent as usize].taffy_node else {
            continue;
        };
        let ordered = visual.children(parent, &state.dom.nodes[parent as usize].children);
        let mut children = Vec::with_capacity(ordered.len());
        crate::systems::inline_layout::structure::append_flat_taffy_children(state, ordered, &mut children);
        // The traversal is derived from the document, which says nothing about
        // derived boxes. They are put back where their slots name, so a box
        // whose owner reordered its children still brackets them.
        state.generated.bracket(parent, &mut children);
        state.layout_tree.set_children(taffy_parent, &children);
    }

    state.visual_order = visual;
}

/// Whether `node`'s layout children are its document children, one for one.
///
/// The children of an inline formatting context's root are attached to the
/// anonymous context box instead, and an element inside one contributes
/// fragments rather than a box of its own.
fn owns_its_children(state: &MountedUiInstance, node: u32) -> bool {
    !state.inline_layout.formats(node)
        && state.nodes[node as usize].computed_style.display != acacia_ui_style::Display::Contents
}
