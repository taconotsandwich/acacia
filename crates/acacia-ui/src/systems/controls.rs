//! Native control interaction: the pointer/keyboard behaviour and rendered
//! decoration for `<toggle>`, `<slider>`, `<input>`, and `<button>` controls.
//!
//! This module is deliberately scripting-free. Control state lives on the
//! runtime DOM instance -- `checked`/`value`/`min`/`max` as attributes, the
//! input's text as an ordered text child, focus/caret as canvas-level runtime state --
//! and is never written back to the authored `.html`. The authored markup only
//! seeds the *initial* state; interaction mutates the in-memory canvas, and a
//! document reload rebuilds from the authored document, resetting everything to
//! the authored baseline (see `replace_canvas_state_document`).
//!
//! The `is_checked`/`is_disabled` accessors this module reads from live on
//! `DomNode`; they also expose control state to `:checked`/`:disabled` style
//! matching. Native decoration supplies fixed accent colours for plain authored
//! control templates, while pseudo-class rules can customize those states.

use acacia_ui_layout::{DirtyFlags, LayoutResult};
use acacia_ui_paint::UiRectInstance;
use acacia_ui_style::TextAlign;
use acacia_ui_text::{ShapedLine, ShapedText};

use crate::canvas_state::UICanvasState;
use crate::dom::{DomNode, DomTree};
use crate::geometry_cache::NodeGeometry;

/// Accent fill for a checked toggle and the played portion of a slider track.
/// Matches the authoring button accent (`#2f6fed`).
const CONTROL_ACCENT: [f32; 4] = [0.184, 0.435, 0.929, 1.0];
/// Slider knob fill, a near-white handle that reads against the track.
const CONTROL_KNOB: [f32; 4] = [0.95, 0.95, 0.97, 1.0];
/// Rendered caret thickness in layout pixels.
const CARET_WIDTH: f32 = 1.5;

#[derive(Clone)]
pub(super) struct TextInputPaintState<'a> {
    pub(super) shaped: Option<&'a ShapedText>,
    pub(super) text: &'a str,
    pub(super) focused: bool,
    pub(super) caret: usize,
    pub(super) composition_range: Option<std::ops::Range<usize>>,
}

/// The interactive control kinds recognised by the native input path. The tag
/// vocabulary matches the authoring templates (`toggle`/`slider`/`input`) and
/// the runtime `<button>` element.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ControlKind {
    Button,
    Toggle,
    Slider,
    TextInput,
}

/// Classify a DOM node as an interactive control, or `None` for a plain
/// element.
pub(super) fn control_kind(node: &DomNode) -> Option<ControlKind> {
    match node.tag.as_str() {
        "button" => Some(ControlKind::Button),
        "toggle" => Some(ControlKind::Toggle),
        "slider" => Some(ControlKind::Slider),
        "input" => Some(ControlKind::TextInput),
        _ => None,
    }
}

/// Walk from `start` up through ancestors to the nearest enabled interactive
/// control (self included). A disabled control is skipped so it does not
/// respond to input; an enabled control ancestor may still handle the event.
pub(super) fn nearest_interactive_control(dom: &DomTree, start: u32) -> Option<u32> {
    let mut current = Some(start);
    while let Some(idx) = current {
        let node = &dom.nodes[idx as usize];
        if control_kind(node).is_some() && !node.is_disabled() {
            return Some(idx);
        }
        current = node.parent;
    }
    None
}

/// Whether `start` is a disabled native control or is contained by one.
/// Events targeted at descendants of disabled controls are suppressed as a
/// unit; otherwise a nested decorative element could still activate the
/// disabled control's enabled ancestor or leak pointer events to consumers.
pub(super) fn is_within_disabled_control(dom: &DomTree, start: u32) -> bool {
    let mut current = Some(start);
    while let Some(idx) = current {
        let node = &dom.nodes[idx as usize];
        if control_kind(node).is_some() && node.is_disabled() {
            return true;
        }
        current = node.parent;
    }
    false
}

/// Absolute layout rect of a node in canvas space, including every ancestor's
/// child scroll offset through the shared paint/hit-test coordinate path.
pub(super) fn absolute_layout_rect(state: &UICanvasState, idx: u32) -> Option<LayoutResult> {
    state.layout_rect(idx)
}

// ---------------------------------------------------------------------------
// Slider
// ---------------------------------------------------------------------------

fn parse_attr_f32(node: &DomNode, name: &str, default: f32) -> f32 {
    node.attribute(name)
        .and_then(acacia_ui_controls::parse_value)
        .unwrap_or(default)
}

/// The slider's `(min, max)` range, defaulting to `0.0..=1.0` to match the C#
/// `Slider` control. A `max` below `min` collapses to a zero-width range.
pub(super) fn slider_range(node: &DomNode) -> (f32, f32) {
    let min = parse_attr_f32(node, "min", 0.0);
    let max = parse_attr_f32(node, "max", 1.0);
    acacia_ui_controls::normalize(min, max)
}

/// The slider's current value, clamped into its range. Absent `value` reads as
/// `min`.
pub(super) fn slider_value(node: &DomNode) -> f32 {
    let (min, max) = slider_range(node);
    parse_attr_f32(node, "value", min).clamp(min, max)
}

/// The slider's fill fraction in `0.0..=1.0`.
pub(super) fn slider_fraction(node: &DomNode) -> f32 {
    let (min, max) = slider_range(node);
    acacia_ui_controls::fraction_of_value(min, max, slider_value(node))
}

/// Stream a computed slider value into the `value` attribute in canonical form,
/// repainting only when the byte-identical text actually changes. The single
/// write path shared by the pointer and keyboard drivers.
fn write_slider_value(state: &mut UICanvasState, idx: u32, value: f32) {
    let formatted = acacia_ui_controls::format_canonical(value);
    let node = &mut state.dom.nodes[idx as usize];
    if node.attribute("value") != Some(formatted.as_str()) {
        node.set_attribute("value", &formatted);
        state.dom.mark_dirty(idx, DirtyFlags::PAINT_DIRTY);
    }
}

/// Map a pointer x (canvas space) onto the slider track and write the resulting
/// clamped value back to the `value` attribute. Pointer positions outside the
/// track clamp to `min`/`max`, which is what gives click-on-track and
/// drag-past-the-edge their expected behaviour.
pub(super) fn set_slider_value_from_pointer(state: &mut UICanvasState, idx: u32, pointer_x: f32) {
    let Some(rect) = absolute_layout_rect(state, idx) else {
        return;
    };
    let (min, max) = slider_range(&state.dom.nodes[idx as usize]);
    let value =
        acacia_ui_controls::value_from_pointer(pointer_x, rect.x, rect.width, 0.0, min, max);
    write_slider_value(state, idx, value);
}

/// Nudge a focused slider's value by a keyboard step and write the clamped
/// result back through the same streaming path as the pointer driver.
pub(super) fn step_slider_value(
    state: &mut UICanvasState,
    idx: u32,
    op: acacia_ui_controls::StepOp,
) {
    let node = &state.dom.nodes[idx as usize];
    let (min, max) = slider_range(node);
    let stepped = acacia_ui_controls::step_value(slider_value(node), min, max, op);
    write_slider_value(state, idx, stepped);
}

// ---------------------------------------------------------------------------
// Text editing
// ---------------------------------------------------------------------------

/// The caret's x offset from the text origin for a UTF-8 byte position.
pub(super) fn caret_offset_x(shaped: Option<&ShapedText>, text: &str, caret: usize) -> f32 {
    let Some(line) = shaped.and_then(|shaped| shaped.lines.first()) else {
        return 0.0;
    };
    line.caret_offset_x(text, caret)
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

fn fill_rect(x: f32, y: f32, width: f32, height: f32, color: [f32; 4]) -> UiRectInstance {
    UiRectInstance::solid([x, y], [width, height], color)
}

fn shaped_line_width(line: &ShapedLine) -> f32 {
    line.glyphs
        .iter()
        .map(|glyph| glyph.layout_x + glyph.advance_width)
        .fold(0.0f32, f32::max)
}

fn text_align_offset_x(align: TextAlign, layout_width: f32, line_width: f32) -> f32 {
    let remaining = (layout_width - line_width).max(0.0);
    match align {
        TextAlign::Center => remaining * 0.5,
        TextAlign::Right => remaining,
        TextAlign::Left | TextAlign::Justify => 0.0,
    }
}

/// Append a control's state-dependent decoration to its cached node geometry:
/// the checkmark fill for a checked toggle, the played fill and knob for a
/// slider, and the caret for a focused text input. `opacity` multiplies the
/// appended alpha so the decoration inherits the node's opacity exactly as the
/// base geometry does.
pub(super) fn append_control_parts(
    geo: &mut NodeGeometry,
    node: &DomNode,
    layout: &LayoutResult,
    text_input: TextInputPaintState<'_>,
    opacity: f32,
) {
    match control_kind(node) {
        Some(ControlKind::Toggle) if node.is_checked() => {
            let inset = (layout.width.min(layout.height) * 0.3).max(0.0);
            let width = (layout.width - 2.0 * inset).max(0.0);
            let height = (layout.height - 2.0 * inset).max(0.0);
            if width > 0.0 && height > 0.0 {
                geo.control_rects.push(fill_rect(
                    layout.x + inset,
                    layout.y + inset,
                    width,
                    height,
                    scale_alpha(CONTROL_ACCENT, opacity),
                ));
            }
        }
        Some(ControlKind::Slider) => {
            let fraction = slider_fraction(node);
            let fill_width = layout.width * fraction;
            if fill_width > 0.0 && layout.height > 0.0 {
                geo.control_rects.push(fill_rect(
                    layout.x,
                    layout.y,
                    fill_width,
                    layout.height,
                    scale_alpha(CONTROL_ACCENT, opacity),
                ));
            }
            let knob = (layout.height * 2.0).max(12.0);
            geo.control_rects.push(fill_rect(
                layout.x + fill_width - knob * 0.5,
                layout.y + layout.height * 0.5 - knob * 0.5,
                knob,
                knob,
                scale_alpha(CONTROL_KNOB, opacity),
            ));
        }
        Some(ControlKind::TextInput) if text_input.focused => {
            let shaped = text_input.shaped;
            let line_width = shaped
                .and_then(|shaped| shaped.lines.first())
                .map(shaped_line_width)
                .unwrap_or(0.0);
            let offset =
                text_align_offset_x(node.computed_style.text_align, layout.width, line_width);
            let caret_x =
                layout.x + offset + caret_offset_x(shaped, text_input.text, text_input.caret);
            let (caret_y, caret_h) = match shaped.and_then(|shaped| shaped.lines.first()) {
                Some(line) => (layout.y + line.y, line.line_height.max(1.0)),
                None => {
                    let height = node.computed_style.font_size.max(1.0);
                    (layout.y + ((layout.height - height) * 0.5).max(0.0), height)
                }
            };
            let color = node.computed_style.color;
            let alpha = if color.a > 0.0 { color.a } else { 1.0 };
            if let (Some(line), Some(range)) = (
                shaped.and_then(|shaped| shaped.lines.first()),
                text_input.composition_range,
            ) {
                let start = caret_offset_x(shaped, text_input.text, range.start);
                let end = caret_offset_x(shaped, text_input.text, range.end);
                let underline_y = layout.y + line.y + line.line_height.max(1.0) - 2.0;
                geo.control_rects.push(fill_rect(
                    layout.x + offset + start.min(end),
                    underline_y,
                    (end - start).abs().max(CARET_WIDTH),
                    1.0,
                    scale_alpha([color.r, color.g, color.b, alpha * 0.65], opacity),
                ));
            }
            geo.control_rects.push(fill_rect(
                caret_x,
                caret_y,
                CARET_WIDTH,
                caret_h,
                scale_alpha([color.r, color.g, color.b, alpha], opacity),
            ));
        }
        _ => {}
    }
}

fn scale_alpha(mut color: [f32; 4], opacity: f32) -> [f32; 4] {
    color[3] *= opacity;
    color
}

#[cfg(test)]
#[path = "../tests/systems/controls/mod.rs"]
mod tests;
