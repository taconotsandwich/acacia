//! How far a focused field scrolls its text so the caret stays in view.
//!
//! The scroll is derived rather than stored: along each axis, the least that
//! brings the caret's line box inside the content box, and none while the text
//! fits. A field of one line scrolls across only; a textarea scrolls down to
//! the caret's line as well. Paint, the pointer and the platform caret all
//! derive it from the same caret and shape, so a press lands on the character
//! it was painted over.

use super::*;

/// The scroll, `[across, down]`, that keeps `caret` inside `content`. Only a
/// multi-line field scrolls down.
fn caret_scroll(content: &Rect, shaped: Option<&ShapedText>, text: &str, caret: usize, multiline: bool) -> [f32; 2] {
    let Some((shaped, at)) =
        shaped.and_then(|shaped| Some((shaped, shaped.caret_rect(text, caret, TextAffinity::Downstream)?)))
    else {
        return [0.0; 2];
    };
    let widest = shaped.lines.iter().map(shaped_line_width).fold(0.0, f32::max);
    let across = least(at.x + CARET_WIDTH, widest + CARET_WIDTH, content.width());
    let bottom = shaped.lines.last().map_or(0.0, |line| line.top + line.line_height);
    let down = if multiline {
        least(at.top + at.height, bottom, content.height())
    } else {
        0.0
    };
    [across, down]
}

/// The least scroll that brings `end` inside a box `extent` long, holding
/// `span`: none while the span fits, and never past where it ends.
fn least(end: f32, span: f32, extent: f32) -> f32 {
    let overflow = span - extent;
    if overflow <= 0.0 {
        return 0.0;
    }
    (end - extent).clamp(0.0, overflow)
}

/// The scroll the field at `idx` paints its text with.
pub fn paint_scroll(
    view: UITreeView<'_, '_>,
    idx: Entity,
    content: &Rect,
    paint: &TextInputPaintState<'_>,
) -> [f32; 2] {
    if !paint.focused || !is_text_input(view, idx) {
        return [0.0; 2];
    }
    let multiline = field_variant::is_multiline(view, idx);
    caret_scroll(content, paint.shaped, paint.text, paint.caret, multiline)
}

/// The scroll `control` painted its text with, from its mounted state.
pub fn field_scroll(view: UITreeView<'_, '_>, state: &MountedUIInstance, control: Entity, content: &Rect) -> [f32; 2] {
    if state.focused_node != Some(control) {
        return [0.0; 2];
    }
    let Some((shaped, text)) = text_input_shape(view, control) else {
        return [0.0; 2];
    };
    let multiline = field_variant::is_multiline(view, control);
    caret_scroll(content, Some(shaped), text, display_caret(view, control), multiline)
}

/// `layout` moved left and up by `scroll`.
pub fn scrolled(layout: &Rect, [across, down]: [f32; 2]) -> Rect {
    acacia_core::engine::rect(layout.x() - across, layout.y() - down, layout.width(), layout.height())
}
