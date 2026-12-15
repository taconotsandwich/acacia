//! Deriving the order a canvas's boxes are traversed in.
//!
//! `order` is a sibling relation, so it is derived for the whole instance
//! rather than per dirty node: moving one item moves every sibling around it.
//! The result is written once into [`MountedUIInstance::visual_order`], and
//! layout, paint and hit testing all walk that one traversal.

use crate::mounted::MountedUIInstance;

/// Derive the traversal every box's children are laid out, painted and
/// hit-tested in, and re-attach the layout children of the boxes it moved.
pub(super) fn refresh_visual_order(state: &mut MountedUIInstance) {
    let mut visual = std::mem::take(&mut state.visual_order);
    let mut moved: Vec<u32> = Vec::new();
    {
        let view = state.view();
        for live in view.live_nodes() {
            let parent = live.index();
            // A box that hands its children to an anonymous inline formatting
            // context, or that sits inside one, does not own the layout nodes
            // under it: its lines are laid out as fragments, not as ordered items.
            // Reading every child's `order` as zero leaves such a box in source
            // order and drops any traversal it recorded before.
            let owns_children = owns_its_children(state, parent);
            let children = view.children(parent);
            let style = live.style();
            let changed = if live.node().tag == "details" {
                let summary = crate::systems::controls::panels::details_summary(view, parent);
                let reordered = summary.and_then(|summary| {
                    if !owns_children || children.first() == Some(&summary) {
                        return None;
                    }
                    let mut order = Vec::with_capacity(children.len());
                    order.push(summary);
                    order.extend(children.iter().copied().filter(|&child| child != summary));
                    Some(order)
                });
                visual.record_explicit(parent, reordered)
            } else {
                visual.record(parent, style, children, |child| {
                    if owns_children { view.style(child).order } else { 0 }
                })
            };
            if changed && owns_children {
                moved.push(parent);
            }
        }
    }

    for parent in moved {
        let Some(taffy_parent) = state.view().live_node(parent).and_then(|n| n.state().taffy_node) else {
            continue;
        };
        let ordered = visual.children(parent, state.view().children(parent));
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
fn owns_its_children(state: &MountedUIInstance, node: u32) -> bool {
    !state.inline_layout.formats(node) && state.style(node).display != acacia_ui_style::Display::Contents
}
