use acacia_core::Rect;
use acacia_ui_style::{ComputedStyle, LengthPercentage, LengthPercentageAuto};
use acacia_ui_text::{ShapedLine, ShapedText};
use std::collections::HashMap;

use crate::mounted::MountedUIInstance;
use crate::systems::geometry::stacking::BoxKey;

pub(super) fn resolve_dimension(value: LengthPercentageAuto, basis: f32) -> Option<f32> {
    match value {
        LengthPercentageAuto::Px(value) => Some(value),
        LengthPercentageAuto::Percent(value) => basis.is_finite().then_some(basis * value / 100.0),
        // No `anchor()` is measured here: one is its fallback, or `auto`.
        LengthPercentageAuto::Calc(id) => basis
            .is_finite()
            .then(|| id.evaluate_anchored(basis, &mut |_, _| None))
            .flatten(),
        LengthPercentageAuto::Auto
        | LengthPercentageAuto::None
        | LengthPercentageAuto::MinContent
        | LengthPercentageAuto::MaxContent
        | LengthPercentageAuto::FitContent
        | LengthPercentageAuto::Content
        | LengthPercentageAuto::Stretch => None,
    }
}

pub(super) fn resolve_length(value: LengthPercentage, basis: f32) -> f32 {
    match value {
        LengthPercentage::Px(value) => value,
        LengthPercentage::Percent(value) => {
            if basis.is_finite() {
                basis * value / 100.0
            } else {
                0.0
            }
        }
        LengthPercentage::Calc(id) => id.evaluate(if basis.is_finite() { basis } else { 0.0 }),
    }
}

pub(super) fn resolve_margin(value: LengthPercentageAuto, basis: f32) -> f32 {
    resolve_dimension(value, basis).unwrap_or(0.0)
}

pub(super) fn expand_inline_edges(rect: Rect, style: &ComputedStyle, basis: f32, left_bp: f32, right_bp: f32) -> Rect {
    let top = resolve_length(style.padding.top, basis) + resolve_length(style.border_width.top, basis);
    let bottom = resolve_length(style.padding.bottom, basis) + resolve_length(style.border_width.bottom, basis);
    Rect {
        x: rect.x - left_bp,
        y: rect.y - top,
        width: rect.width + left_bp + right_bp,
        height: rect.height + top + bottom,
    }
}

/// Grow the bound of the stretch `key` names, (box, line, stretch of the
/// box on that line), to cover `rect`.
pub(super) fn extend_bound(
    bounds: &mut HashMap<(BoxKey, usize, usize), Rect>,
    key: (BoxKey, usize, usize),
    rect: Rect,
) {
    bounds
        .entry(key)
        .and_modify(|bound| *bound = union(*bound, rect))
        .or_insert(rect);
}

pub(super) fn union_rects(rects: &[Rect]) -> Option<Rect> {
    rects.iter().copied().reduce(union)
}

fn union(left: Rect, right: Rect) -> Rect {
    let x = left.x.min(right.x);
    let y = left.y.min(right.y);
    let right_edge = (left.x + left.width).max(right.x + right.width);
    let bottom = (left.y + left.height).max(right.y + right.height);
    Rect {
        x,
        y,
        width: right_edge - x,
        height: bottom - y,
    }
}

pub(super) fn inline_parent_origin(
    state: &MountedUIInstance,
    root: u32,
    node: u32,
    global_boxes: &HashMap<u32, Rect>,
) -> [f32; 2] {
    let Some(parent) = state.dom().node(node).parent else {
        return [0.0, 0.0];
    };
    if parent != root && state.inline_layout.context_root(parent) == Some(root) {
        global_boxes.get(&parent).map_or([0.0, 0.0], |rect| [rect.x, rect.y])
    } else {
        [0.0, 0.0]
    }
}

pub(super) fn translate_shape(shape: &mut ShapedText, x: f32, y: f32) {
    for line in &mut shape.lines {
        line.top += y;
        move_line_content(line, x, y);
    }
}

/// Put the baseline of every line of `shape` where a line box built on whole
/// device pixels, at `device_ratio` device pixels per layout pixel, holds
/// it: as far below the line's top as [`crate::mounted::line_span`] reaches
/// above it, the place an inline formatting context gives the same text.
pub(in crate::systems) fn place_baselines_on_device_pixels(shape: &mut ShapedText, device_ratio: f32) {
    for line in &mut shape.lines {
        let [above, _] = crate::mounted::line_span(line.ascent, line.descent, line.line_height, device_ratio);
        let shift = line.top + above - line.y;
        move_line_content(line, 0.0, shift);
    }
}

/// Move what `line` draws -- its baseline, its glyphs and its rules -- by `x`
/// and `y`, leaving its top where it is.
fn move_line_content(line: &mut ShapedLine, x: f32, y: f32) {
    line.y += y;
    for glyph in &mut line.glyphs {
        glyph.layout_x += x;
        glyph.x += x;
        glyph.y += y;
    }
    // The rules are placed against the same origin as the glyphs they mark,
    // so a line that moves takes them with it.
    for rule in &mut line.decorations {
        rule.x += x;
        rule.underline_top += y;
        rule.line_through_top += y;
        rule.overline_top += y;
    }
}
