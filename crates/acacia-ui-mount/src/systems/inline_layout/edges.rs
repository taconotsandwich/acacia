//! Inline-box edge metrics, fragmentation breaks, and vertical-align baselines.

use acacia_core::Entity;
use acacia_text::Direction;
use acacia_ui_style::{BoxDecorationBreak, ComputedStyle, Display, Overflow, Position, PseudoElement, VerticalAlign};

use crate::ecs_dom::UITreeView;
use crate::mounted::MountedUIInstance;
use crate::systems::geometry::stacking::BoxKey;

use super::geometry::{resolve_dimension, resolve_length, resolve_margin};

#[derive(Clone, Copy, Default)]
pub(super) struct OwnerEdgeInsets {
    pub(super) margin_left: f32,
    pub(super) margin_right: f32,
    pub(super) bp_left: f32,
    pub(super) bp_right: f32,
    pub(super) clone_breaks: bool,
    pub(super) rtl: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(super) struct Edge {
    pub(super) margin: f32,
    pub(super) bp: f32,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(super) struct EdgeFlags {
    pub(super) opens: bool,
    pub(super) closes: bool,
}

impl OwnerEdgeInsets {
    pub(super) fn has_horizontal(self) -> bool {
        self.margin_left != 0.0 || self.margin_right != 0.0 || self.bp_left != 0.0 || self.bp_right != 0.0
    }

    pub(super) fn start(self) -> Edge {
        if self.rtl { self.right() } else { self.left() }
    }

    pub(super) fn end(self) -> Edge {
        if self.rtl { self.left() } else { self.right() }
    }

    fn left(self) -> Edge {
        Edge {
            margin: self.margin_left,
            bp: self.bp_left,
        }
    }

    fn right(self) -> Edge {
        Edge {
            margin: self.margin_right,
            bp: self.bp_right,
        }
    }

    pub(super) fn sides(self, flags: EdgeFlags, leftmost: bool, rightmost: bool) -> [Edge; 2] {
        let (left_applies, right_applies) = if self.rtl {
            (flags.closes, flags.opens)
        } else {
            (flags.opens, flags.closes)
        };
        let side = |outer: bool, applies: bool, edge: Edge| Edge {
            margin: if outer && applies { edge.margin } else { 0.0 },
            bp: if outer && (applies || self.clone_breaks) {
                edge.bp
            } else {
                0.0
            },
        };
        [
            side(leftmost, left_applies, self.left()),
            side(rightmost, right_applies, self.right()),
        ]
    }
}

pub(super) fn owner_edges(style: &ComputedStyle, basis: f32) -> OwnerEdgeInsets {
    OwnerEdgeInsets {
        margin_left: resolve_margin(style.margin.left, basis),
        margin_right: resolve_margin(style.margin.right, basis),
        bp_left: resolve_length(style.border_width.left, basis) + resolve_length(style.padding.left, basis),
        bp_right: resolve_length(style.border_width.right, basis) + resolve_length(style.padding.right, basis),
        clone_breaks: style.box_decoration_break == BoxDecorationBreak::Clone,
        rtl: style.direction == Direction::Rtl,
    }
}

pub(super) fn item_style<'a>(
    view: UITreeView<'a, '_>,
    state: &'a MountedUIInstance,
    node: Entity,
    pseudo: Option<PseudoElement>,
) -> &'a ComputedStyle {
    if let Some(slot) = pseudo {
        if let Some(style) = state.inline_layout.inline_pseudos.get(&(node, slot)) {
            return style;
        }
        if let Some(generated) = state.generated.get(node, slot) {
            return &generated.computed_style;
        }
    }
    view.style(node)
}

pub(super) fn parent_style<'a>(
    view: UITreeView<'a, '_>,
    root: Entity,
    owners: &[Entity],
    node: Entity,
    pseudo: Option<PseudoElement>,
) -> &'a ComputedStyle {
    if pseudo.is_some() {
        return view.style(node);
    }
    for &owner in owners.iter().rev() {
        if owner != node {
            return view.style(owner);
        }
    }
    view.style(root)
}

pub(super) fn effective_owners(
    view: UITreeView<'_, '_>,
    root: Entity,
    node: Entity,
    owners: &[Entity],
    pseudo: Option<PseudoElement>,
) -> Vec<BoxKey> {
    let mut list: Vec<BoxKey> = owners
        .iter()
        .copied()
        .filter(|&owner| view.style(owner).display != Display::Contents)
        .map(BoxKey::Element)
        .collect();
    if node != root
        && view.is_element(node)
        && view.style(node).display != Display::Contents
        && !list.contains(&BoxKey::Element(node))
    {
        list.push(BoxKey::Element(node));
    }
    if let Some(slot) = pseudo {
        list.push(BoxKey::Generated { owner: node, slot });
    }
    list
}

pub(super) fn box_style<'a>(view: UITreeView<'a, '_>, state: &'a MountedUIInstance, key: BoxKey) -> &'a ComputedStyle {
    match key {
        BoxKey::Element(node) => view.style(node),
        BoxKey::Generated { owner, slot } => item_style(view, state, owner, Some(slot)),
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

pub(super) fn box_baseline_in_border_box(style: &ComputedStyle, border_height: f32, baseline: Option<f32>) -> f32 {
    if style.overflow_x != Overflow::Visible || style.overflow_y != Overflow::Visible {
        return border_height;
    }
    baseline.unwrap_or(border_height)
}

pub(super) fn atomic_baseline(laid_out: &acacia_ui_layout::AtomicLayout) -> Option<f32> {
    laid_out.last_baseline.or(laid_out.first_baseline)
}

pub(super) fn box_metrics(style: &ComputedStyle, size: [f32; 2], baseline: Option<f32>, basis: f32) -> BoxMetrics {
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

const FALLBACK_ASCENT: f32 = 0.8;
const FALLBACK_DESCENT: f32 = 0.2;
const FALLBACK_X_HEIGHT: f32 = 0.5;

#[derive(Clone, Copy, Debug)]
pub(super) struct FontBox {
    pub(super) font_size: f32,
    pub(super) ascent: f32,
    pub(super) descent: f32,
    pub(super) x_height: f32,
}

impl FontBox {
    pub(super) fn half_leading_split(self, line_height: f32) -> [f32; 2] {
        let half_leading = (line_height - (self.ascent + self.descent)) * 0.5;
        [self.ascent + half_leading, self.descent + half_leading]
    }
}

pub(super) fn font_box(view: UITreeView<'_, '_>, style: &ComputedStyle, scale: f32) -> FontBox {
    use acacia_text::FontMetrics;

    let metrics = view
        .fonts
        .unit_metrics(&style.font_family, style.font_weight, style.font_style);
    let font_size = style.font_size * scale;
    FontBox {
        font_size,
        ascent: view.on_device_pixels(metrics.ascent.unwrap_or(FALLBACK_ASCENT) * font_size),
        descent: view.on_device_pixels(metrics.descent.unwrap_or(FALLBACK_DESCENT) * font_size),
        x_height: metrics.x_height.unwrap_or(FALLBACK_X_HEIGHT) * font_size,
    }
}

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

pub(super) fn chain_baseline_shift(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    root: Entity,
    owners: &[Entity],
    pseudo: Option<(Entity, PseudoElement)>,
    scale: f32,
) -> Result<f32, VerticalAlign> {
    let generated = pseudo.map(|(node, slot)| item_style(view, state, node, Some(slot)));
    let mut parent = font_box(view, view.style(root), scale);
    let mut shift = 0.0;
    for style in owners.iter().map(|&owner| view.style(owner)).chain(generated) {
        let font = font_box(view, style, scale);
        let line_height = view.line_height(style, font.font_size);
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

pub(super) fn chain_relative_offset(
    view: UITreeView<'_, '_>,
    root: Entity,
    node: Entity,
    basis_w: f32,
    basis_h: f32,
) -> [f32; 2] {
    let dir = view.style(root).direction;
    let mut offset = [0.0f32, 0.0f32];
    let mut curr = node;
    while curr != root {
        if view.is_element(curr) {
            let style = view.style(curr);
            if style.display != Display::Contents {
                let delta = relative_offset(style, dir, basis_w, basis_h);
                offset[0] += delta[0];
                offset[1] += delta[1];
            }
        }
        let Some(parent) = view.parent(curr) else {
            break;
        };
        curr = parent;
    }
    offset
}
