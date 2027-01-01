use std::collections::HashMap;

use acacia_core::{Entity, Rect};
use acacia_text::{ShapedLine, ShapedText};
use acacia_ui_style::{ComputedStyle, LengthPercentage, LengthPercentageAuto};

use crate::ecs_dom::UITreeView;
use crate::mounted::MountedUIInstance;
use crate::systems::geometry::stacking::BoxKey;

pub(super) fn resolve_dimension(value: LengthPercentageAuto, basis: f32) -> Option<f32> {
    match value {
        LengthPercentageAuto::Px(value) => Some(value),
        LengthPercentageAuto::Percent(value) => basis.is_finite().then_some(basis * value / 100.0),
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
    acacia_core::engine::rect(
        rect.x() - left_bp,
        rect.y() - top,
        rect.width() + left_bp + right_bp,
        rect.height() + top + bottom,
    )
}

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
    let x = left.x().min(right.x());
    let y = left.y().min(right.y());
    let right_edge = (left.x() + left.width()).max(right.x() + right.width());
    let bottom = (left.y() + left.height()).max(right.y() + right.height());
    acacia_core::engine::rect(x, y, right_edge - x, bottom - y)
}

pub(super) fn inline_parent_origin(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    root: Entity,
    node: Entity,
    global_boxes: &HashMap<Entity, Rect>,
) -> [f32; 2] {
    let Some(parent) = view.parent(node) else {
        return [0.0, 0.0];
    };
    if parent != root && state.inline_layout.context_root(parent) == Some(root) {
        global_boxes
            .get(&parent)
            .map_or([0.0, 0.0], |rect| [rect.x(), rect.y()])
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

pub(in crate::systems) fn place_baselines_on_device_pixels(shape: &mut ShapedText, device_ratio: f32) {
    for line in &mut shape.lines {
        let [above, _] = crate::mounted::line_span(line.ascent, line.descent, line.line_height, device_ratio);
        let shift = line.top + above - line.y;
        move_line_content(line, 0.0, shift);
    }
}

fn move_line_content(line: &mut ShapedLine, x: f32, y: f32) {
    line.y += y;
    for glyph in &mut line.glyphs {
        glyph.layout_x += x;
        glyph.x += x;
        glyph.y += y;
    }
    for rule in &mut line.decorations {
        rule.x += x;
        rule.underline_top += y;
        rule.line_through_top += y;
        rule.overline_top += y;
    }
}
