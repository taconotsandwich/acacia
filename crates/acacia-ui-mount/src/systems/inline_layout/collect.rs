//! What a context's lines hold: its text, and the boxes between it at the
//! size each takes on a line.

use acacia_core::Rect;
use acacia_ui_style::{BoxSizing, Display, LengthPercentageAuto, Position, PseudoElement};
use acacia_ui_text::PreparedText;

use crate::canvas_state::BlockChildSlot;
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
    let mut owners = Vec::new();
    if let Some(split) = state.inline_layout.splits.get(&root) {
        let prepend_before = run_index == 0 && split.slots.first() == Some(&BlockChildSlot::InlineRun(0));
        let append_after = run_index + 1 == split.run_children.len()
            && split.slots.last() == Some(&BlockChildSlot::InlineRun(run_index));
        if prepend_before {
            push_pseudo(state, root, PseudoElement::Before, &owners, &mut items);
        }
        for &child in &split.run_children[run_index] {
            collect_child(state, child, root, width, &mut owners, &mut items);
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
    collect_items(state, root, root, width, &mut owners, &mut items);
    push_pseudo(state, root, PseudoElement::After, &owners, &mut items);
    items
}

fn push_pseudo(state: &MountedUiInstance, node: u32, slot: PseudoElement, owners: &[u32], items: &mut Vec<InlineItem>) {
    let Some(pseudo_style) = state.inline_layout.inline_pseudos.get(&(node, slot)) else {
        return;
    };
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
            collect_items(state, child, root, width, owners, items);
        }
        push_pseudo(state, child, PseudoElement::After, owners, items);
        if !unboxed {
            owners.pop();
        }
    } else if state.inline_layout.box_owner.get(&child) == Some(&root) && in_flow(state, child) {
        items.push(InlineItem::Box {
            node: child,
            owners: owners.clone(),
            size: box_size(state, root, child, width),
        });
    }
}

pub(super) fn definite_content_height(state: &MountedUiInstance, container: u32, line_width: f32) -> f32 {
    let style = state.style(container);
    let definite_prop = !matches!(
        style.height,
        LengthPercentageAuto::Auto
            | LengthPercentageAuto::None
            | LengthPercentageAuto::MinContent
            | LengthPercentageAuto::MaxContent
            | LengthPercentageAuto::FitContent
            | LengthPercentageAuto::Content
    );
    if !definite_prop {
        return f32::INFINITY;
    }
    if line_width.is_finite()
        && let Some(taffy_node) = state.view().live_node(container).and_then(|n| n.state().taffy_node)
    {
        return state.layout_tree.content_box(taffy_node).1.max(0.0);
    }
    if let LengthPercentageAuto::Px(value) = style.height {
        let inset = if style.box_sizing == BoxSizing::BorderBox {
            sides_vertical(style, line_width)
        } else {
            0.0
        };
        return (value - inset).max(0.0);
    }
    f32::INFINITY
}

fn box_size(state: &MountedUiInstance, root: u32, node: u32, line_width: f32) -> [f32; 2] {
    let view = state.view();
    let live = view.live_node(node);
    let fallback = live
        .as_ref()
        .and_then(|n| n.state().taffy_node)
        .map(|node| state.layout_tree.layout(node))
        .unwrap_or(Rect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        });
    let replaced_size = live.as_ref().and_then(|n| n.state().last_replaced_size);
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
    let basis_height = definite_content_height(state, root, line_width);
    let extra_w = if style.box_sizing == BoxSizing::ContentBox {
        horizontal
    } else {
        0.0
    };
    let extra_h = if style.box_sizing == BoxSizing::ContentBox {
        vertical
    } else {
        0.0
    };
    let specified_w = resolve_dimension(style.width, line_width).map(|w| w + extra_w);
    let specified_h = resolve_dimension(style.height, basis_height).map(|h| h + extra_h);
    let (width, height) = match (specified_w, specified_h) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => {
            let h = if let Some([nw, nh]) = replaced_size
                && nw > 0.0
                && nh > 0.0
            {
                let ratio = style
                    .aspect_ratio
                    .filter(|r| r.is_finite() && *r > 0.0)
                    .unwrap_or(nw / nh);
                (w - horizontal).max(0.0) / ratio + vertical
            } else if let Some(ratio) = style.aspect_ratio.filter(|r| r.is_finite() && *r > 0.0) {
                (w - horizontal).max(0.0) / ratio + vertical
            } else {
                intrinsic.map_or(fallback.height, |size| size[1] + vertical)
            };
            (w, h)
        }
        (None, Some(h)) => {
            let w = if let Some([nw, nh]) = replaced_size
                && nw > 0.0
                && nh > 0.0
            {
                let ratio = style
                    .aspect_ratio
                    .filter(|r| r.is_finite() && *r > 0.0)
                    .unwrap_or(nw / nh);
                (h - vertical).max(0.0) * ratio + horizontal
            } else if let Some(ratio) = style.aspect_ratio.filter(|r| r.is_finite() && *r > 0.0) {
                (h - vertical).max(0.0) * ratio + horizontal
            } else {
                intrinsic.map_or(fallback.width, |size| size[0] + horizontal)
            };
            (w, h)
        }
        (None, None) => {
            if let Some([nw, nh]) = replaced_size
                && nw > 0.0
                && nh > 0.0
            {
                let ratio = style
                    .aspect_ratio
                    .filter(|r| r.is_finite() && *r > 0.0)
                    .unwrap_or(nw / nh);
                let (mut rw, mut rh) = (nw, nh);
                if let Some(max_w) = resolve_dimension(style.max_width, line_width) {
                    let content_max = if style.box_sizing == BoxSizing::BorderBox {
                        (max_w - horizontal).max(0.0)
                    } else {
                        max_w.max(0.0)
                    };
                    if rw > content_max {
                        rw = content_max;
                        rh = rw / ratio;
                    }
                }
                if let Some(max_h) = resolve_dimension(style.max_height, basis_height) {
                    let content_max = if style.box_sizing == BoxSizing::BorderBox {
                        (max_h - vertical).max(0.0)
                    } else {
                        max_h.max(0.0)
                    };
                    if rh > content_max {
                        rh = content_max;
                        rw = rh * ratio;
                    }
                }
                (rw + horizontal, rh + vertical)
            } else {
                (
                    intrinsic.map_or(fallback.width, |size| size[0] + horizontal),
                    intrinsic.map_or(fallback.height, |size| size[1] + vertical),
                )
            }
        }
    };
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
