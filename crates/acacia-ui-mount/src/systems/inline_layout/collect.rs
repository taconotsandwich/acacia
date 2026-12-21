//! What a context's lines hold: its text, and the boxes between it, not yet sized.

use acacia_core::Entity;
use acacia_text::PreparedText;
use acacia_ui_style::{Display, Position, PseudoElement};

use crate::canvas_state::BlockChildSlot;
use crate::ecs_dom::UITreeView;
use crate::mounted::MountedUIInstance;

use super::format::InlineItem;

pub(super) fn collect_context_run(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    root: Entity,
    run_index: usize,
) -> Vec<InlineItem> {
    let mut items = Vec::new();
    let mut owners = Vec::new();
    if let Some(split) = state.inline_layout.splits.get(&root) {
        let prepend_before = run_index == 0 && split.slots.first() == Some(&BlockChildSlot::InlineRun(0));
        let append_after = run_index + 1 == split.run_children.len()
            && split.slots.last() == Some(&BlockChildSlot::InlineRun(run_index));
        if prepend_before {
            push_pseudo(view, state, root, PseudoElement::Before, &owners, &mut items);
        }
        for &child in &split.run_children[run_index] {
            collect_child(view, state, child, root, &mut owners, &mut items);
        }
        if append_after {
            push_pseudo(view, state, root, PseudoElement::After, &owners, &mut items);
        }
        return items;
    }
    push_pseudo(view, state, root, PseudoElement::Before, &owners, &mut items);
    if let Some(text) = view.text(root)
        && !text.is_empty()
    {
        items.push(InlineItem::Text {
            node: root,
            owners: Vec::new(),
            pseudo: None,
            text: PreparedText::verbatim(text),
        });
    }
    collect_items(view, state, root, root, &mut owners, &mut items);
    push_pseudo(view, state, root, PseudoElement::After, &owners, &mut items);
    items
}

fn push_pseudo(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    node: Entity,
    slot: PseudoElement,
    owners: &[Entity],
    items: &mut Vec<InlineItem>,
) {
    if let Some(pseudo_style) = state.inline_layout.inline_pseudos.get(&(node, slot)) {
        let Some(text) = pseudo_style.content.text() else {
            return;
        };
        if text.is_empty() || pseudo_style.display == Display::None {
            return;
        }
        items.push(InlineItem::Text {
            node,
            owners: owners.to_vec(),
            pseudo: Some(slot),
            text: PreparedText::verbatim(text),
        });
        return;
    }
    let Some(generated) = state.generated.get(node, slot) else {
        return;
    };
    let in_flex_grid = crate::systems::geometry::stacking::owner_makes_pseudo_flex_or_grid_item(view, node);
    if super::pseudo_is_inline_atomic(&generated.computed_style, in_flex_grid) {
        items.push(InlineItem::Box {
            node,
            pseudo: Some(slot),
            owners: owners.to_vec(),
            size: [0.0, 0.0],
            baseline: None,
        });
    }
}

fn collect_items(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    element: Entity,
    root: Entity,
    owners: &mut Vec<Entity>,
    items: &mut Vec<InlineItem>,
) {
    for &child in view.children(element) {
        collect_child(view, state, child, root, owners, items);
    }
}

fn collect_child(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    child: Entity,
    root: Entity,
    owners: &mut Vec<Entity>,
    items: &mut Vec<InlineItem>,
) {
    if view.style(child).display == Display::None {
        return;
    }
    if state.inline_layout.context_root(child) == Some(root) {
        if view.is_text(child) {
            if let Some(text) = view.text(child) {
                items.push(InlineItem::Text {
                    node: child,
                    owners: owners.clone(),
                    pseudo: None,
                    text: PreparedText::verbatim(text),
                });
            }
            return;
        }
        let tag = view.tag(child);
        if tag == "br" {
            items.push(InlineItem::Break {
                node: child,
                owners: owners.clone(),
            });
            return;
        }
        if tag == "wbr" {
            items.push(InlineItem::Wbr {
                node: child,
                owners: owners.clone(),
            });
            return;
        }
        let unboxed = view.style(child).display == Display::Contents;
        if !unboxed {
            owners.push(child);
        }
        push_pseudo(view, state, child, PseudoElement::Before, owners, items);
        if let Some(text) = view.text(child) {
            if !text.is_empty() {
                items.push(InlineItem::Text {
                    node: child,
                    owners: owners.clone(),
                    pseudo: None,
                    text: PreparedText::verbatim(text),
                });
            }
        } else {
            collect_items(view, state, child, root, owners, items);
        }
        push_pseudo(view, state, child, PseudoElement::After, owners, items);
        if !unboxed {
            owners.pop();
        }
    } else if state.inline_layout.box_owner.get(&child) == Some(&root) && in_flow(view, child) {
        items.push(InlineItem::Box {
            node: child,
            pseudo: None,
            owners: owners.clone(),
            size: [0.0, 0.0],
            baseline: None,
        });
    }
}

fn in_flow(view: UITreeView<'_, '_>, node: Entity) -> bool {
    let style = view.style(node);
    style.display != Display::None && !matches!(style.position, Position::Absolute | Position::Fixed)
}
