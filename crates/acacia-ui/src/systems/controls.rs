//! Native control interaction: the pointer/keyboard behaviour and rendered
//! decoration for `<toggle>`, `<slider>`, `<input>`, and `<button>` controls.
//!
//! This module is deliberately scripting-free. Control state lives on the
//! runtime DOM instance -- `checked`/`value`/`min`/`max` as attributes, the
//! input's text as `text_content`, focus/caret as canvas-level runtime state --
//! and is never written back to the authored `.html`. The authored markup only
//! seeds the *initial* state; interaction mutates the in-memory canvas, and a
//! document reload rebuilds from the authored document, resetting everything to
//! the authored baseline (see `replace_canvas_state_document`).
//!
//! The `is_checked`/`is_disabled` accessors this module reads from live on
//! `DomNode`; they are the queryable surface the `:checked`/`:disabled` style
//! wave (W16) builds on. This wave paints control decoration natively (the
//! authored control templates are plain styled boxes with no checkmark or knob)
//! with fixed accent colours; W16's pseudo-class styling supersedes those.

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

/// Absolute layout rect of a node in canvas space, accumulated from the root by
/// summing each ancestor's relative layout offset -- the same origin threading
/// the paint and hit-test paths use (scroll offsets excluded, matching them).
pub(super) fn absolute_layout_rect(state: &UICanvasState, idx: u32) -> Option<LayoutResult> {
    let mut chain = Vec::new();
    let mut current = Some(idx);
    while let Some(i) = current {
        chain.push(i);
        current = state.dom.nodes[i as usize].parent;
    }

    let mut x = 0.0;
    let mut y = 0.0;
    let mut result = None;
    for &i in chain.iter().rev() {
        let taffy = state.dom.nodes[i as usize].taffy_node?;
        let layout = state.layout_tree.layout(taffy);
        x += layout.x;
        y += layout.y;
        result = Some(LayoutResult {
            x,
            y,
            width: layout.width,
            height: layout.height,
        });
    }
    result
}

// ---------------------------------------------------------------------------
// Slider
// ---------------------------------------------------------------------------

fn parse_attr_f32(node: &DomNode, name: &str, default: f32) -> f32 {
    node.attribute(name)
        .and_then(|value| value.trim().parse::<f32>().ok())
        .filter(|value| value.is_finite())
        .unwrap_or(default)
}

/// The slider's `(min, max)` range, defaulting to `0.0..=1.0` to match the C#
/// `Slider` control. A `max` below `min` collapses to a zero-width range.
pub(super) fn slider_range(node: &DomNode) -> (f32, f32) {
    let min = parse_attr_f32(node, "min", 0.0);
    let max = parse_attr_f32(node, "max", 1.0);
    if max < min {
        (min, min)
    } else {
        (min, max)
    }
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
    if max > min {
        let span = f64::from(max) - f64::from(min);
        ((f64::from(slider_value(node)) - f64::from(min)) / span).clamp(0.0, 1.0) as f32
    } else {
        0.0
    }
}

fn slider_value_at_fraction(min: f32, max: f32, fraction: f32) -> f32 {
    let min = f64::from(min);
    let max = f64::from(max);
    let fraction = f64::from(fraction.clamp(0.0, 1.0));
    (min + (max - min) * fraction).clamp(min, max) as f32
}

/// Map a pointer x (canvas space) onto the slider track and write the resulting
/// clamped value back to the `value` attribute, repainting only when it
/// actually changes. Pointer positions outside the track clamp to `min`/`max`,
/// which is what gives click-on-track and drag-past-the-edge their expected
/// behaviour.
pub(super) fn set_slider_value_from_pointer(state: &mut UICanvasState, idx: u32, pointer_x: f32) {
    let Some(rect) = absolute_layout_rect(state, idx) else {
        return;
    };
    let (min, max) = slider_range(&state.dom.nodes[idx as usize]);
    let fraction = if rect.width > 0.0 {
        ((pointer_x - rect.x) / rect.width).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let value = slider_value_at_fraction(min, max, fraction);
    let formatted = format!("{value}");
    let node = &mut state.dom.nodes[idx as usize];
    if node.attribute("value") != Some(formatted.as_str()) {
        node.set_attribute("value", &formatted);
        state.dom.mark_dirty(idx, DirtyFlags::PAINT_DIRTY);
    }
}

// ---------------------------------------------------------------------------
// Text editing
// ---------------------------------------------------------------------------

/// Which editing keys fired this frame. Printable characters arrive separately
/// as committed text (winit's `TextInput`), never through these flags.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiTextEditKeys {
    pub backspace: bool,
    pub delete: bool,
    pub left: bool,
    pub right: bool,
    pub home: bool,
    pub end: bool,
}

impl UiTextEditKeys {
    /// Whether any edit key fired this frame.
    pub(crate) fn any(&self) -> bool {
        self.backspace || self.delete || self.left || self.right || self.home || self.end
    }
}

/// Apply this frame's caret navigation, deletions, and inserted text to
/// `(text, caret)`, returning the new `(text, caret)`. Navigation and deletion
/// are applied first, then printable characters are inserted at the caret.
/// `caret` is a char index in `0..=text.chars().count()`; control characters in
/// `typed` are ignored (IME/composition is out of scope for v1).
pub(super) fn apply_text_edit(
    text: &str,
    caret: usize,
    typed: &str,
    keys: UiTextEditKeys,
) -> (String, usize) {
    let mut chars: Vec<char> = text.chars().collect();
    let mut caret = caret.min(chars.len());

    if keys.home {
        caret = 0;
    }
    if keys.end {
        caret = chars.len();
    }
    if keys.left {
        caret = caret.saturating_sub(1);
    }
    if keys.right && caret < chars.len() {
        caret += 1;
    }
    if keys.backspace && caret > 0 {
        chars.remove(caret - 1);
        caret -= 1;
    }
    if keys.delete && caret < chars.len() {
        chars.remove(caret);
    }

    for ch in typed.chars() {
        if ch.is_control() {
            continue;
        }
        chars.insert(caret, ch);
        caret += 1;
    }

    (chars.into_iter().collect(), caret)
}

/// The caret's x offset from the text origin, given the shaped input text and a
/// char-index caret. Caret at 0 (or empty text) sits at the origin; a caret
/// past the last glyph sits at the run's trailing edge. Glyph index is treated
/// as char index, which holds for the simple Latin text v1 targets.
pub(super) fn caret_offset_x(shaped: Option<&ShapedText>, caret: usize) -> f32 {
    let Some(line) = shaped.and_then(|shaped| shaped.lines.first()) else {
        return 0.0;
    };
    if caret == 0 || line.glyphs.is_empty() {
        return 0.0;
    }
    if caret >= line.glyphs.len() {
        let last = line.glyphs.last().expect("glyphs non-empty checked above");
        return last.x + last.width;
    }
    line.glyphs[caret].x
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
        .map(|glyph| glyph.x + glyph.width)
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
    shaped: Option<&ShapedText>,
    focused: bool,
    caret: usize,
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
        Some(ControlKind::TextInput) if focused => {
            let line_width = shaped
                .and_then(|shaped| shaped.lines.first())
                .map(shaped_line_width)
                .unwrap_or(0.0);
            let offset =
                text_align_offset_x(node.computed_style.text_align, layout.width, line_width);
            let caret_x = layout.x + offset + caret_offset_x(shaped, caret);
            let (caret_y, caret_h) = match shaped.and_then(|shaped| shaped.lines.first()) {
                Some(line) => (layout.y + line.y, line.line_height.max(1.0)),
                None => {
                    let height = node.computed_style.font_size.max(1.0);
                    (layout.y + ((layout.height - height) * 0.5).max(0.0), height)
                }
            };
            let color = node.computed_style.color;
            let alpha = if color.a > 0.0 { color.a } else { 1.0 };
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
mod tests {
    use super::*;
    use crate::dom::DomNode;

    fn toggle(checked: Option<&str>) -> DomNode {
        let mut node = DomNode::new("toggle");
        if let Some(value) = checked {
            node.set_attribute("checked", value);
        }
        node
    }

    #[test]
    fn control_kind_classifies_by_tag() {
        assert_eq!(
            control_kind(&DomNode::new("button")),
            Some(ControlKind::Button)
        );
        assert_eq!(
            control_kind(&DomNode::new("toggle")),
            Some(ControlKind::Toggle)
        );
        assert_eq!(
            control_kind(&DomNode::new("slider")),
            Some(ControlKind::Slider)
        );
        assert_eq!(
            control_kind(&DomNode::new("input")),
            Some(ControlKind::TextInput)
        );
        assert_eq!(control_kind(&DomNode::new("div")), None);
    }

    #[test]
    fn is_checked_treats_present_non_false_as_on() {
        assert!(!toggle(None).is_checked());
        assert!(toggle(Some("true")).is_checked());
        assert!(toggle(Some("checked")).is_checked());
        assert!(!toggle(Some("false")).is_checked());
    }

    #[test]
    fn slider_range_defaults_to_unit_interval() {
        assert_eq!(slider_range(&DomNode::new("slider")), (0.0, 1.0));
    }

    #[test]
    fn slider_value_clamps_into_range() {
        let mut node = DomNode::new("slider");
        node.set_attribute("min", "10");
        node.set_attribute("max", "20");
        node.set_attribute("value", "100");
        assert_eq!(slider_value(&node), 20.0);
        node.set_attribute("value", "-5");
        assert_eq!(slider_value(&node), 10.0);
        node.set_attribute("value", "15");
        assert!((slider_fraction(&node) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn slider_fraction_is_zero_for_degenerate_range() {
        let mut node = DomNode::new("slider");
        node.set_attribute("min", "5");
        node.set_attribute("max", "5");
        assert_eq!(slider_fraction(&node), 0.0);
    }

    #[test]
    fn slider_rejects_non_finite_numeric_attributes() {
        let mut node = DomNode::new("slider");
        node.set_attribute("min", "NaN");
        node.set_attribute("max", "inf");
        node.set_attribute("value", "-inf");

        assert_eq!(slider_range(&node), (0.0, 1.0));
        assert_eq!(slider_value(&node), 0.0);
        assert_eq!(slider_fraction(&node), 0.0);
    }

    #[test]
    fn slider_math_stays_finite_when_f32_range_span_overflows() {
        let min = -3.4e38_f32;
        let max = 3.4e38_f32;
        let mut node = DomNode::new("slider");
        node.set_attribute("min", &min.to_string());
        node.set_attribute("max", &max.to_string());
        node.set_attribute("value", "0");

        assert!((slider_fraction(&node) - 0.5).abs() < 1e-6);
        assert!(slider_value_at_fraction(min, max, 0.25).is_finite());
        assert_eq!(slider_value_at_fraction(min, max, 0.0), min);
        assert_eq!(slider_value_at_fraction(min, max, 1.0), max);
    }

    #[test]
    fn text_edit_inserts_typed_characters_at_caret() {
        let (text, caret) = apply_text_edit("ac", 1, "b", UiTextEditKeys::default());
        assert_eq!(text, "abc");
        assert_eq!(caret, 2);
    }

    #[test]
    fn text_edit_ignores_control_characters() {
        let keys = UiTextEditKeys::default();
        let (text, caret) = apply_text_edit("", 0, "\u{8}\t\r\n", keys);
        assert_eq!(text, "");
        assert_eq!(caret, 0);
    }

    #[test]
    fn text_edit_backspace_removes_before_caret() {
        let keys = UiTextEditKeys {
            backspace: true,
            ..Default::default()
        };
        let (text, caret) = apply_text_edit("abc", 2, "", keys);
        assert_eq!(text, "ac");
        assert_eq!(caret, 1);
    }

    #[test]
    fn text_edit_delete_removes_at_caret() {
        let keys = UiTextEditKeys {
            delete: true,
            ..Default::default()
        };
        let (text, caret) = apply_text_edit("abc", 1, "", keys);
        assert_eq!(text, "ac");
        assert_eq!(caret, 1);
    }

    #[test]
    fn text_edit_navigation_moves_caret_only() {
        let left = UiTextEditKeys {
            left: true,
            ..Default::default()
        };
        assert_eq!(apply_text_edit("abc", 2, "", left), ("abc".to_owned(), 1));
        let right = UiTextEditKeys {
            right: true,
            ..Default::default()
        };
        assert_eq!(apply_text_edit("abc", 1, "", right), ("abc".to_owned(), 2));
        let home = UiTextEditKeys {
            home: true,
            ..Default::default()
        };
        assert_eq!(apply_text_edit("abc", 3, "", home), ("abc".to_owned(), 0));
        let end = UiTextEditKeys {
            end: true,
            ..Default::default()
        };
        assert_eq!(apply_text_edit("abc", 0, "", end), ("abc".to_owned(), 3));
    }

    #[test]
    fn text_edit_navigation_clamps_at_bounds() {
        let left = UiTextEditKeys {
            left: true,
            ..Default::default()
        };
        assert_eq!(apply_text_edit("abc", 0, "", left).1, 0);
        let right = UiTextEditKeys {
            right: true,
            ..Default::default()
        };
        assert_eq!(apply_text_edit("abc", 3, "", right).1, 3);
    }

    #[test]
    fn caret_offset_x_is_zero_without_glyphs() {
        assert_eq!(caret_offset_x(None, 0), 0.0);
        assert_eq!(caret_offset_x(None, 5), 0.0);
    }
}
