use acacia_core::Rect;
use acacia_ui_style::{ComputedStyle, LengthPercentage, LengthPercentageAuto};
use acacia_ui_text::ShapedText;
use std::collections::HashMap;

use crate::mounted::MountedUiInstance;

pub(super) fn resolve_dimension(value: LengthPercentageAuto, basis: f32) -> Option<f32> {
    match value {
        LengthPercentageAuto::Px(value) => Some(value),
        LengthPercentageAuto::Percent(value) => basis.is_finite().then_some(basis * value / 100.0),
        LengthPercentageAuto::Calc(id) => basis.is_finite().then(|| id.evaluate(basis)),
        LengthPercentageAuto::Auto
        | LengthPercentageAuto::None
        | LengthPercentageAuto::MinContent
        | LengthPercentageAuto::MaxContent
        | LengthPercentageAuto::FitContent
        | LengthPercentageAuto::Content => None,
    }
}

fn resolve_length(value: LengthPercentage, basis: f32) -> f32 {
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

pub(super) fn sides_horizontal(style: &ComputedStyle, basis: f32) -> f32 {
    resolve_length(style.padding.left, basis)
        + resolve_length(style.padding.right, basis)
        + resolve_length(style.border_width.left, basis)
        + resolve_length(style.border_width.right, basis)
}

pub(super) fn sides_vertical(style: &ComputedStyle, basis: f32) -> f32 {
    resolve_length(style.padding.top, basis)
        + resolve_length(style.padding.bottom, basis)
        + resolve_length(style.border_width.top, basis)
        + resolve_length(style.border_width.bottom, basis)
}

pub(super) fn expand_inline_rect(rect: Rect, style: &ComputedStyle, basis: f32) -> Rect {
    let left = resolve_length(style.padding.left, basis) + resolve_length(style.border_width.left, basis);
    let right = resolve_length(style.padding.right, basis) + resolve_length(style.border_width.right, basis);
    let top = resolve_length(style.padding.top, basis) + resolve_length(style.border_width.top, basis);
    let bottom = resolve_length(style.padding.bottom, basis) + resolve_length(style.border_width.bottom, basis);
    Rect {
        x: rect.x - left,
        y: rect.y - top,
        width: rect.width + left + right,
        height: rect.height + top + bottom,
    }
}

pub(super) fn extend_bound(bounds: &mut HashMap<(u32, usize), Rect>, key: (u32, usize), rect: Rect) {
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
    state: &MountedUiInstance,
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
        line.y += y;
        for glyph in &mut line.glyphs {
            glyph.layout_x += x;
            glyph.x += x;
            glyph.y += y;
        }
        // The rules are placed against the same origin as the glyphs they
        // mark, so a shape that moves takes them with it.
        for rule in &mut line.decorations {
            rule.x += x;
            rule.underline_top += y;
            rule.line_through_top += y;
            rule.overline_top += y;
        }
    }
}
