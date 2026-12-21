//! Deriving the order a canvas's boxes are traversed in.

use acacia_core::Entity;
use acacia_ecs::World;

use crate::ecs_dom::{UITreeView, UIWorldViews};
use crate::mounted::MountedUIInstance;

/// Derive the traversal every box's children are laid out, painted and
/// hit-tested in, and re-attach the layout children of the boxes it moved.
pub(super) fn refresh_visual_order(world: &World, state: &mut MountedUIInstance) {
    let mut visual = std::mem::take(&mut state.visual_order);
    let mut moved: Vec<Entity> = Vec::new();
    let views = UIWorldViews::new(world);
    {
        let view = views.tree_parts(
            state.root(),
            &state.visual_order,
            &state.popups,
            &state.font_metrics,
            state.device_ratio,
        );
        for parent in view.pre_order() {
            let owns_children = owns_its_children(view, state, parent);
            let children = view.children(parent);
            let style = view.style(parent);
            let changed = if view.tag(parent) == "details" {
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

    state.visual_order = visual;
    for parent in moved {
        let view = views.tree_parts(
            state.root(),
            &state.visual_order,
            &state.popups,
            &state.font_metrics,
            state.device_ratio,
        );
        let Some(taffy_parent) = view.taffy_node(parent) else {
            continue;
        };
        let ordered = view.visual_children(parent);
        let mut children = Vec::with_capacity(ordered.len());
        crate::systems::inline_layout::structure::append_flat_taffy_children(
            view,
            &state.inline_layout,
            &state.generated,
            ordered,
            &mut children,
        );
        state.generated.bracket(parent, &mut children);
        state.layout_tree.set_children(taffy_parent, &children);
    }
}

fn owns_its_children(view: UITreeView<'_, '_>, state: &MountedUIInstance, node: Entity) -> bool {
    !state.inline_layout.formats(node) && view.style(node).display != acacia_ui_style::Display::Contents
}
