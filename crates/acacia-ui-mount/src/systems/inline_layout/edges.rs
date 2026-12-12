//! Inline-box edge metrics, fragmentation breaks, and vertical-align baselines.

use acacia_ui_style::{
    BoxDecorationBreak, ComputedStyle, Direction, Display, Overflow, Position, PseudoElement, VerticalAlign,
};

use crate::mounted::MountedUiInstance;

use super::geometry::{resolve_dimension, resolve_length, resolve_margin};

#[derive(Clone, Copy, Default)]
pub(super) struct OwnerEdgeInsets {
    pub(super) margin_left: f32,
    pub(super) margin_right: f32,
    pub(super) bp_left: f32,
    pub(super) bp_right: f32,
    pub(super) clone_breaks: bool,
}

impl OwnerEdgeInsets {
    pub(super) fn has_horizontal(self) -> bool {
        self.margin_left != 0.0 || self.margin_right != 0.0 || self.bp_left != 0.0 || self.bp_right != 0.0
    }
}

pub(super) fn owner_edges(style: &ComputedStyle, basis: f32) -> OwnerEdgeInsets {
    OwnerEdgeInsets {
        margin_left: resolve_margin(style.margin.left, basis),
        margin_right: resolve_margin(style.margin.right, basis),
        bp_left: resolve_length(style.border_width.left, basis) + resolve_length(style.padding.left, basis),
        bp_right: resolve_length(style.border_width.right, basis) + resolve_length(style.padding.right, basis),
        clone_breaks: style.box_decoration_break == BoxDecorationBreak::Clone,
    }
}

pub(super) fn item_style(state: &MountedUiInstance, node: u32, pseudo: Option<PseudoElement>) -> &ComputedStyle {
    if let Some(slot) = pseudo
        && let Some(style) = state.inline_layout.inline_pseudos.get(&(node, slot))
    {
        return style;
    }
    state.style(node)
}

pub(super) fn parent_style<'a>(
    state: &'a MountedUiInstance,
    root: u32,
    owners: &[u32],
    node: u32,
    pseudo: Option<PseudoElement>,
) -> &'a ComputedStyle {
    if pseudo.is_some() {
        return state.style(node);
    }
    for &owner in owners.iter().rev() {
        if owner != node {
            return state.style(owner);
        }
    }
    state.style(root)
}

pub(super) fn effective_owners(state: &MountedUiInstance, root: u32, node: u32, owners: &[u32]) -> Vec<u32> {
    let mut list: Vec<u32> = owners
        .iter()
        .copied()
        .filter(|&owner| state.style(owner).display != Display::Contents)
        .collect();
    if node != root
        && state.dom().node(node).is_element()
        && state.style(node).display != Display::Contents
        && !list.contains(&node)
    {
        list.push(node);
    }
    list
}

#[derive(Clone, Copy)]
pub(super) struct BoxMetrics {
    pub(super) margin_left: f32,
    pub(super) margin_right: f32,
    pub(super) margin_top: f32,
    pub(super) outer_height: f32,
    pub(super) baseline_offset: f32,
}

pub(super) fn box_baseline_in_border_box(state: &MountedUiInstance, node: u32, border_height: f32) -> f32 {
    let style = state.style(node);
    if style.overflow_x != Overflow::Visible || style.overflow_y != Overflow::Visible {
        return border_height;
    }
    if let Some(baseline) = direct_context_last_baseline(state, node) {
        return baseline;
    }
    if let Some(taffy_node) = state.view().live_node(node).and_then(|n| n.state().taffy_node)
        && let Some(baseline) = state.layout_tree.resolved_baseline(taffy_node)
    {
        return baseline;
    }
    border_height
}

fn direct_context_last_baseline(state: &MountedUiInstance, node: u32) -> Option<f32> {
    if !state.inline_layout.contexts.contains_key(&node) {
        return None;
    }
    let run_count = state.inline_layout.run_count(node);
    for run in (0..run_count).rev() {
        let context = state.inline_layout.context_at(node, run);
        if let Some(last) = context.last_baseline {
            let layout = state.layout_tree.layout(context.taffy_node);
            return Some(layout.y + last);
        }
    }
    None
}

pub(super) fn box_metrics(state: &MountedUiInstance, node: u32, size: [f32; 2], basis: f32) -> BoxMetrics {
    let style = state.style(node);
    let margin_left = resolve_margin(style.margin.left, basis);
    let margin_right = resolve_margin(style.margin.right, basis);
    let margin_top = resolve_margin(style.margin.top, basis);
    let margin_bottom = resolve_margin(style.margin.bottom, basis);
    let outer_height = margin_top + size[1] + margin_bottom;
    let border_baseline = box_baseline_in_border_box(state, node, size[1]);
    let baseline_offset = if style.overflow_x != Overflow::Visible || style.overflow_y != Overflow::Visible {
        outer_height
    } else {
        margin_top + border_baseline
    };
    BoxMetrics {
        margin_left,
        margin_right,
        margin_top,
        outer_height,
        baseline_offset,
    }
}

/// Top edge relative to the line's alphabetic baseline (`None` for `top`/`bottom`).
pub(super) fn baseline_relative_top(
    align: VerticalAlign,
    outer_height: f32,
    box_baseline: f32,
    line_height: f32,
    parent_font_size: f32,
) -> Option<f32> {
    match align {
        VerticalAlign::Baseline => Some(-box_baseline),
        VerticalAlign::Sub => Some(parent_font_size * 0.2 - box_baseline),
        VerticalAlign::Super => Some(-parent_font_size * 0.35 - box_baseline),
        VerticalAlign::Length(length) => Some(-length.resolve(line_height) - box_baseline),
        VerticalAlign::Middle => Some(-(parent_font_size * 0.25) - outer_height * 0.5),
        VerticalAlign::TextTop => Some(-(parent_font_size * 0.8)),
        VerticalAlign::TextBottom => Some(parent_font_size * 0.2 - outer_height),
        VerticalAlign::Top | VerticalAlign::Bottom => None,
    }
}

fn relative_offset(style: &ComputedStyle, direction: Direction, basis_w: f32, basis_h: f32) -> [f32; 2] {
    if style.position != Position::Relative {
        return [0.0, 0.0];
    }
    let left = resolve_dimension(style.inset.left, basis_w);
    let right = resolve_dimension(style.inset.right, basis_w);
    let dx = match direction {
        Direction::Ltr => left.or_else(|| right.map(|v| -v)).unwrap_or(0.0),
        Direction::Rtl => right.map(|v| -v).or(left).unwrap_or(0.0),
    };
    let top = resolve_dimension(style.inset.top, basis_h);
    let bottom = resolve_dimension(style.inset.bottom, basis_h);
    let dy = top.or_else(|| bottom.map(|v| -v)).unwrap_or(0.0);
    [dx, dy]
}

/// Visual offset from `position: relative` along `node`'s ancestor chain inside `root`.
pub(super) fn chain_relative_offset(
    state: &MountedUiInstance,
    root: u32,
    node: u32,
    basis_w: f32,
    basis_h: f32,
) -> [f32; 2] {
    let dir = state.style(root).direction;
    let mut offset = [0.0f32, 0.0f32];
    let mut curr = node;
    while curr != root {
        let dom = state.dom().node(curr);
        if dom.is_element() {
            let style = state.style(curr);
            if style.display != Display::Contents {
                let delta = relative_offset(style, dir, basis_w, basis_h);
                offset[0] += delta[0];
                offset[1] += delta[1];
            }
        }
        let Some(parent) = dom.parent else {
            break;
        };
        curr = parent;
    }
    offset
}

/// Baseline shift relative to the line's alphabetic baseline for inline text (`None` for `top`/`bottom`).
pub(super) fn text_baseline_delta(
    align: VerticalAlign,
    ascent: f32,
    descent: f32,
    line_height: f32,
    parent_font_size: f32,
) -> Option<f32> {
    baseline_relative_top(align, ascent + descent, ascent, line_height, parent_font_size).map(|top| top + ascent)
}
