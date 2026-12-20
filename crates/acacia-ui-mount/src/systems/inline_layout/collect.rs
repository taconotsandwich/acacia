//! What a context's lines hold: its text, and the boxes between it, not yet
//! sized.

use acacia_ui_style::{Display, Position, PseudoElement};
use acacia_ui_text::PreparedText;

use crate::canvas_state::BlockChildSlot;
use crate::mounted::MountedUIInstance;

use super::format::InlineItem;

/// What `root`'s `run_index` lines hold, in source order. Each box is
/// unsized: the layout sizes it for the width the lines get.
pub(super) fn collect_context_run(state: &MountedUIInstance, root: u32, run_index: usize) -> Vec<InlineItem> {
    let mut items = Vec::new();
    let mut owners = Vec::new();
    if let Some(split) = state.inline_layout.splits.get(&root) {
        let prepend_before = run_index == 0 && split.slots.first() == Some(&BlockChildSlot::InlineRun(0));
        let append_after = run_index + 1 == split.run_children.len()
            && split.slots.last() == Some(&BlockChildSlot::InlineRun(run_index));
        if prepend_before {
            push_pseudo(state, root, PseudoElement::Before, &owners, &mut items);
        }
        for &child in &split.run_children[run_index] {
            collect_child(state, child, root, &mut owners, &mut items);
        }
        if append_after {
            push_pseudo(state, root, PseudoElement::After, &owners, &mut items);
        }
        return items;
    }
    push_pseudo(state, root, PseudoElement::Before, &owners, &mut items);
    if let Some(text) = state.text_at(root)
        && !text.is_empty()
    {
        items.push(InlineItem::Text {
            node: root,
            owners: Vec::new(),
            pseudo: None,
            text: PreparedText::verbatim(text),
        });
    }
    collect_items(state, root, root, &mut owners, &mut items);
    push_pseudo(state, root, PseudoElement::After, &owners, &mut items);
    items
}

fn push_pseudo(state: &MountedUIInstance, node: u32, slot: PseudoElement, owners: &[u32], items: &mut Vec<InlineItem>) {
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
    let in_flex_grid = crate::systems::geometry::stacking::owner_makes_pseudo_flex_or_grid_item(state.view(), node);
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
    state: &MountedUIInstance,
    element: u32,
    root: u32,
    owners: &mut Vec<u32>,
    items: &mut Vec<InlineItem>,
) {
    for &child in state.view().children(element) {
        collect_child(state, child, root, owners, items);
    }
}

fn collect_child(state: &MountedUIInstance, child: u32, root: u32, owners: &mut Vec<u32>, items: &mut Vec<InlineItem>) {
    if state.style(child).display == Display::None {
        return;
    }
    if state.inline_layout.context_root(child) == Some(root) {
        let dom_node = state.view().node(child);
        if dom_node.is_text() {
            if let Some(text) = state.text_at(child) {
                items.push(InlineItem::Text {
                    node: child,
                    owners: owners.clone(),
                    pseudo: None,
                    text: PreparedText::verbatim(text),
                });
            }
            return;
        }
        if dom_node.tag == "br" {
            items.push(InlineItem::Break {
                node: child,
                owners: owners.clone(),
            });
            return;
        }
        if dom_node.tag == "wbr" {
            items.push(InlineItem::Wbr {
                node: child,
                owners: owners.clone(),
            });
            return;
        }
        let unboxed = state.style(child).display == Display::Contents;
        if !unboxed {
            owners.push(child);
        }
        push_pseudo(state, child, PseudoElement::Before, owners, items);
        if let Some(text) = state.text_at(child) {
            if !text.is_empty() {
                items.push(InlineItem::Text {
                    node: child,
                    owners: owners.clone(),
                    pseudo: None,
                    text: PreparedText::verbatim(text),
                });
            }
        } else {
            collect_items(state, child, root, owners, items);
        }
        push_pseudo(state, child, PseudoElement::After, owners, items);
        if !unboxed {
            owners.pop();
        }
    } else if state.inline_layout.box_owner.get(&child) == Some(&root) && in_flow(state, child) {
        items.push(InlineItem::Box {
            node: child,
            pseudo: None,
            owners: owners.clone(),
            size: [0.0, 0.0],
            baseline: None,
        });
    }
}

/// Whether a box inside a line takes room on it. One that is not displayed
/// takes none, and one positioned absolutely is laid out against its
/// containing block instead, the way a closed or open popup written inside a
/// label is: neither moves the words around it.
fn in_flow(state: &MountedUIInstance, node: u32) -> bool {
    let style = state.style(node);
    style.display != Display::None && !matches!(style.position, Position::Absolute | Position::Fixed)
}
