//! How far a focused single-line field scrolls its text so the caret stays in
//! view.
//!
//! The scroll is derived rather than stored: the least that brings the caret
//! inside the content box, and none while the line fits. Paint, the pointer
//! and the platform caret all derive it from the same caret and shape, so a
//! press lands on the character it was painted over.

use super::*;

/// The scroll that keeps `caret` inside a content box `width` wide.
fn caret_scroll(width: f32, shaped: Option<&ShapedText>, text: &str, caret: usize) -> f32 {
    let Some(line) = shaped.and_then(|shaped| shaped.lines.first()) else {
        return 0.0;
    };
    let overflow = shaped_line_width(line) + CARET_WIDTH - width;
    if overflow <= 0.0 {
        return 0.0;
    }
    (line.caret_offset_x(text, caret) + CARET_WIDTH - width).clamp(0.0, overflow)
}

/// The scroll the field at `idx` paints its text with.
pub(in crate::systems) fn paint_scroll(
    view: MountedDom<'_>,
    idx: u32,
    content: &LayoutResult,
    paint: &TextInputPaintState<'_>,
) -> f32 {
    if !paint.focused || !is_text_input(view, idx) || field_variant::is_multiline(view, idx) {
        return 0.0;
    }
    caret_scroll(content.width, paint.shaped, paint.text, paint.caret)
}

/// The scroll `control` painted its text with, from its mounted state.
pub(in crate::systems) fn field_scroll(
    state: &MountedUiInstance,
    control: u32,
    content: &LayoutResult,
) -> f32 {
    if state.focused_node != Some(control) || field_variant::is_multiline(state.view(), control) {
        return 0.0;
    }
    let Some((shaped, text)) = text_input_shape(state, control) else {
        return 0.0;
    };
    caret_scroll(
        content.width,
        Some(shaped),
        text,
        display_caret(state, control),
    )
}

/// `layout` moved left by `scroll`.
pub(in crate::systems) fn scrolled(layout: &LayoutResult, scroll: f32) -> LayoutResult {
    LayoutResult {
        x: layout.x - scroll,
        ..*layout
    }
}
