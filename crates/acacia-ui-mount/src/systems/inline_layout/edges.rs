//! Inline-box edge metrics, fragmentation breaks, and vertical-align baselines.

use acacia_ui_style::{
    BoxDecorationBreak, ComputedStyle, Direction, Display, Overflow, Position, PseudoElement, VerticalAlign,
};

use crate::mounted::MountedUiInstance;
use crate::systems::geometry::stacking::BoxKey;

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

/// The inline boxes an item of `node` inside `owners` sits in, outermost
/// first: the elements that form a box, then, for generated content, the
/// `pseudo` box of `node` that holds it.
pub(super) fn effective_owners(
    state: &MountedUiInstance,
    root: u32,
    node: u32,
    owners: &[u32],
    pseudo: Option<PseudoElement>,
) -> Vec<BoxKey> {
    let mut list: Vec<BoxKey> = owners
        .iter()
        .copied()
        .filter(|&owner| state.style(owner).display != Display::Contents)
        .map(BoxKey::Element)
        .collect();
    if node != root
        && state.dom().node(node).is_element()
        && state.style(node).display != Display::Contents
        && !list.contains(&BoxKey::Element(node))
    {
        list.push(BoxKey::Element(node));
    }
    if let Some(slot) = pseudo {
        list.push(BoxKey::Generated { owner: node, slot });
    }
    list
}

/// The computed style of the inline box `key`.
pub(super) fn box_style(state: &MountedUiInstance, key: BoxKey) -> &ComputedStyle {
    match key {
        BoxKey::Element(node) => state.style(node),
        BoxKey::Generated { owner, slot } => item_style(state, owner, Some(slot)),
    }
}

#[derive(Clone, Copy)]
pub(super) struct BoxMetrics {
    pub(super) margin_left: f32,
    pub(super) margin_right: f32,
    pub(super) margin_top: f32,
    pub(super) outer_height: f32,
    pub(super) baseline_offset: f32,
}

/// Where an atomic inline box's baseline sits from the top of its border
/// box, given the baseline its layout reported: none, or a box that clips
/// its overflow, aligns its bottom margin edge (CSS 2.1 §10.8.1).
pub(super) fn box_baseline_in_border_box(style: &ComputedStyle, border_height: f32, baseline: Option<f32>) -> f32 {
    if style.overflow_x != Overflow::Visible || style.overflow_y != Overflow::Visible {
        return border_height;
    }
    baseline.unwrap_or(border_height)
}

/// The baseline an atomic inline box laid out as `laid_out` aligns: an
/// inline-block's last line box, else the first baseline its layout
/// reported (an inline-flex, inline-grid or inline-table, or a control).
pub(super) fn atomic_baseline(laid_out: &acacia_ui_layout::AtomicLayout) -> Option<f32> {
    laid_out.last_baseline.or(laid_out.first_baseline)
}

pub(super) fn box_metrics(
    state: &MountedUiInstance,
    node: u32,
    size: [f32; 2],
    baseline: Option<f32>,
    basis: f32,
) -> BoxMetrics {
    let style = state.style(node);
    let margin_left = resolve_margin(style.margin.left, basis);
    let margin_right = resolve_margin(style.margin.right, basis);
    let margin_top = resolve_margin(style.margin.top, basis);
    let margin_bottom = resolve_margin(style.margin.bottom, basis);
    let outer_height = margin_top + size[1] + margin_bottom;
    let border_baseline = box_baseline_in_border_box(style, size[1], baseline);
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

/// How far a font that states no vertical metrics is taken to rise above
/// and drop below the baseline, and its x-height, in ems.
const FALLBACK_ASCENT: f32 = 0.8;
const FALLBACK_DESCENT: f32 = 0.2;
const FALLBACK_X_HEIGHT: f32 = 0.5;

/// What line layout reads of the first available font of a box, in
/// pixels: its em, how far its content area reaches above and below the
/// baseline (CSS 2.1 §10.6.1), and its x-height.
#[derive(Clone, Copy, Debug)]
pub(super) struct FontBox {
    pub(super) font_size: f32,
    pub(super) ascent: f32,
    pub(super) descent: f32,
    pub(super) x_height: f32,
}

impl FontBox {
    /// The ascent and descent of an inline box `line_height` tall in this
    /// font: its content area with half the leading above and half below
    /// (CSS 2.1 §10.8.1).
    pub(super) fn half_leading_split(self, line_height: f32) -> [f32; 2] {
        let half_leading = (line_height - (self.ascent + self.descent)) * 0.5;
        [self.ascent + half_leading, self.descent + half_leading]
    }
}

/// The [`FontBox`] of a box styled `style`, with its text drawn `scale`
/// times its computed size.
pub(super) fn font_box(state: &MountedUiInstance, style: &ComputedStyle, scale: f32) -> FontBox {
    use acacia_ui_style::units::FontMetrics;

    let metrics = state
        .font_metrics
        .unit_metrics(&style.font_family, style.font_weight, style.font_style);
    let font_size = style.font_size * scale;
    FontBox {
        font_size,
        ascent: metrics.ascent.unwrap_or(FALLBACK_ASCENT) * font_size,
        descent: metrics.descent.unwrap_or(FALLBACK_DESCENT) * font_size,
        x_height: metrics.x_height.unwrap_or(FALLBACK_X_HEIGHT) * font_size,
    }
}

/// Where the top of a box `outer_height` tall, its baseline `box_baseline`
/// below its top, sits relative to the baseline of the box it is in, whose
/// font is `parent` (CSS 2.1 §10.8.1); `None` for `top` and `bottom`, which
/// align to the line box instead.
pub(super) fn baseline_relative_top(
    align: VerticalAlign,
    outer_height: f32,
    box_baseline: f32,
    line_height: f32,
    parent: FontBox,
) -> Option<f32> {
    match align {
        VerticalAlign::Baseline => Some(-box_baseline),
        VerticalAlign::Sub => Some(parent.font_size * 0.2 - box_baseline),
        VerticalAlign::Super => Some(-parent.font_size * 0.35 - box_baseline),
        VerticalAlign::Length(length) => Some(-length.resolve(line_height) - box_baseline),
        VerticalAlign::Middle => Some(-(parent.x_height * 0.5) - outer_height * 0.5),
        VerticalAlign::TextTop => Some(-parent.ascent),
        VerticalAlign::TextBottom => Some(parent.descent - outer_height),
        VerticalAlign::Top | VerticalAlign::Bottom => None,
    }
}

/// How far below the root inline box's baseline sits the baseline of what
/// is inside the inline boxes `owners` (outermost first) and, when it is
/// generated content, the `pseudo` box of the last of them. Each box is
/// aligned against the box it is in, so the shifts add up (CSS 2.1
/// §10.8.1); a box aligned to the line box instead ends the chain, and its
/// `top` or `bottom` is returned.
pub(super) fn chain_baseline_shift(
    state: &MountedUiInstance,
    root: u32,
    owners: &[u32],
    pseudo: Option<(u32, PseudoElement)>,
    scale: f32,
) -> Result<f32, VerticalAlign> {
    let generated = pseudo.map(|(node, slot)| item_style(state, node, Some(slot)));
    let mut parent = font_box(state, state.style(root), scale);
    let mut shift = 0.0;
    for style in owners.iter().map(|&owner| state.style(owner)).chain(generated) {
        let font = font_box(state, style, scale);
        let line_height = style.line_height.resolve(font.font_size);
        let [ascent, descent] = font.half_leading_split(line_height);
        let top = baseline_relative_top(style.vertical_align, ascent + descent, ascent, line_height, parent)
            .ok_or(style.vertical_align)?;
        shift += top + ascent;
        parent = font;
    }
    Ok(shift)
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
