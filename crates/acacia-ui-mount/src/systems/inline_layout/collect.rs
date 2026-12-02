//! What a context's lines hold: its text, and the boxes between it at the
//! size each takes on a line.

use acacia_core::Rect;
use acacia_ui_style::{Display, Position};
use acacia_ui_text::PreparedText;

use crate::mounted::MountedUiInstance;

use super::format::InlineItem;
use super::geometry::{resolve_dimension, sides_horizontal, sides_vertical};

/// What `root`'s `run_index` lines hold, in source order, with every box at the size it
/// takes on a line `width` wide.
pub(super) fn collect_context_run(
    state: &MountedUiInstance,
    root: u32,
    run_index: usize,
    width: f32,
) -> Vec<InlineItem> {
    let mut items = Vec::new();
    if let Some(split) = state.inline_layout.splits.get(&root) {
        for &child in &split.run_children[run_index] {
            collect_child(state, child, root, width, &mut Vec::new(), &mut items);
        }
        return items;
    }
    if let Some(text) = state.text_at(root) {
        items.push(InlineItem::Text {
            node: root,
            owners: Vec::new(),
            text: PreparedText::verbatim(text),
        });
    }
    collect_items(state, root, root, width, &mut Vec::new(), &mut items);
    items
}

fn collect_items(
    state: &MountedUiInstance,
    element: u32,
    root: u32,
    width: f32,
    owners: &mut Vec<u32>,
    items: &mut Vec<InlineItem>,
) {
    for &child in state.view().children(element) {
        collect_child(state, child, root, width, owners, items);
    }
}

fn collect_child(
    state: &MountedUiInstance,
    child: u32,
    root: u32,
    width: f32,
    owners: &mut Vec<u32>,
    items: &mut Vec<InlineItem>,
) {
    if state.style(child).display == Display::None {
        return;
    }
    if state.inline_layout.context_root(child) == Some(root) {
        if let Some(text) = state.text_at(child) {
            items.push(InlineItem::Text {
                node: child,
                owners: owners.clone(),
                text: PreparedText::verbatim(text),
            });
        } else {
            owners.push(child);
            collect_items(state, child, root, width, owners, items);
            owners.pop();
        }
    } else if state.inline_layout.box_owner.get(&child) == Some(&root) && in_flow(state, child) {
        items.push(InlineItem::Box {
            node: child,
            size: box_size(state, child, width),
        });
    }
}

fn box_size(state: &MountedUiInstance, node: u32, line_width: f32) -> [f32; 2] {
    let fallback = state.nodes[node as usize]
        .taffy_node
        .map(|node| state.layout_tree.layout(node))
        .unwrap_or(Rect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        });
    let style = state.style(node);
    let intrinsic = state.inline_layout.contexts.get(&node).map(|context| {
        if line_width.is_finite() {
            context.intrinsic_size
        } else {
            context.max_content_size
        }
    });
    let horizontal = sides_horizontal(style, line_width);
    let vertical = sides_vertical(style, line_width);
    let width = resolve_dimension(style.width, line_width)
        .unwrap_or_else(|| intrinsic.map_or(fallback.width, |size| size[0] + horizontal));
    let height = resolve_dimension(style.height, line_width)
        .unwrap_or_else(|| intrinsic.map_or(fallback.height, |size| size[1] + vertical));
    [width.max(0.0), height.max(0.0)]
}

/// Whether a box inside a line takes room on it. One that is not displayed
/// takes none, and one positioned absolutely is laid out against its
/// containing block instead, the way a closed or open popup written inside a
/// label is: neither moves the words around it.
fn in_flow(state: &MountedUiInstance, node: u32) -> bool {
    let style = state.style(node);
    style.display != Display::None && !matches!(style.position, Position::Absolute | Position::Fixed)
}
