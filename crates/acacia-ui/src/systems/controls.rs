//! Native control interaction: the pointer/keyboard behaviour and rendered
//! decoration for `<toggle>`, `<slider>`, `<input>`, and `<button>` controls.
//!
//! This module is deliberately scripting-free. Control state lives on the
//! mounted instance -- `checked`/`value`/`min`/`max` as mounted values, the
//! input's text as an ordered text child, focus/caret as canvas-level runtime
//! state -- and is never written back to the authored document. The authored
//! markup only seeds the *initial* state; interaction mutates the mounted
//! instance, and a document reload mounts the authored document again,
//! resetting everything to the authored baseline (see
//! `replace_canvas_state_document`).
//!
//! The `is_checked`/`is_disabled` accessors this module reads answer from the
//! mounted values; they also expose control state to `:checked`/`:disabled`
//! style matching. Native decoration supplies fixed accent colours for plain
//! authored control templates, while pseudo-class rules can customize those
//! states.

use acacia_ui_controls::{TextFieldPolicy, TextFieldState, TextSelection};
use acacia_ui_layout::{DirtyFlags, LayoutResult};
use acacia_ui_paint::UiRectInstance;
use acacia_ui_style::{Color, ComputedStyle, TextAlign};
use acacia_ui_text::{ShapedLine, ShapedText, TextAffinity, TextHit};

use crate::geometry_cache::NodeGeometry;
use crate::mounted::{MountedDom, MountedUiInstance};

/// Accent fill for a checked toggle and the played portion of a slider track.
/// Matches the authoring button accent (`#2f6fed`).
const CONTROL_ACCENT: [f32; 4] = [0.184, 0.435, 0.929, 1.0];
/// Slider knob fill, a near-white handle that reads against the track.
const CONTROL_KNOB: [f32; 4] = [0.95, 0.95, 0.97, 1.0];
/// Rendered caret thickness in layout pixels.
const CARET_WIDTH: f32 = 1.5;
/// Fill behind selected text: the control accent, translucent enough that the
/// glyphs it covers keep their own colour.
const SELECTION_FILL: [f32; 4] = [0.184, 0.435, 0.929, 0.35];
/// Alpha multiplier applied to a text input's own colour when it paints a
/// derived placeholder, so the hint reads as muted next to committed text.
const PLACEHOLDER_ALPHA: f32 = 0.5;

#[derive(Clone)]
pub(super) struct TextInputPaintState<'a> {
    pub(super) shaped: Option<&'a ShapedText>,
    pub(super) text: &'a str,
    pub(super) focused: bool,
    pub(super) caret: usize,
    /// Selected bytes of the displayed text, empty for a plain caret.
    pub(super) selection: std::ops::Range<usize>,
    pub(super) composition_range: Option<std::ops::Range<usize>>,
}

/// The interactive control kinds recognised by the native input path. The tag
/// vocabulary matches the authoring templates (`toggle`/`slider`/`input`) and
/// the runtime `<button>` element.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ControlKind {
    Button,
    Toggle,
    Slider,
    TextInput,
}

/// Classify a mounted node as an interactive control, or `None` for a plain
/// element.
pub(crate) fn control_kind(view: MountedDom<'_>, idx: u32) -> Option<ControlKind> {
    match view.node(idx).tag.as_str() {
        "button" => Some(ControlKind::Button),
        "toggle" => Some(ControlKind::Toggle),
        "slider" => Some(ControlKind::Slider),
        "input" => Some(ControlKind::TextInput),
        _ => None,
    }
}

/// What a text input's authored attributes let an edit do to it.
///
/// `readonly` follows the same rule as `disabled` and `checked`: any value but
/// an explicit `"false"` turns it on, so bare `readonly` and `readonly="true"`
/// both hold. A `type="password"` field is a secret, and a secret is never
/// handed to the clipboard.
///
/// A control the document gives no text slot is read-only for the same reason:
/// there is nowhere to put a new value. Saying so here is what keeps a cut from
/// handing text over that the field then fails to remove.
pub(super) fn text_field_policy(state: &MountedUiInstance, idx: u32) -> TextFieldPolicy {
    let view = state.view();
    TextFieldPolicy {
        read_only: state.document().text_slot(idx).is_none()
            || matches!(view.value(idx, "readonly"), Some(value) if value != "false"),
        secret: view.value(idx, "type") == Some("password"),
    }
}

/// Walk from `start` up through ancestors to the nearest enabled interactive
/// control (self included). A disabled control is skipped so it does not
/// respond to input; an enabled control ancestor may still handle the event.
pub(super) fn nearest_interactive_control(view: MountedDom<'_>, start: u32) -> Option<u32> {
    let mut current = Some(start);
    while let Some(idx) = current {
        if control_kind(view, idx).is_some() && !view.is_disabled(idx) {
            return Some(idx);
        }
        current = view.parent(idx);
    }
    None
}

/// Whether `start` is a disabled native control or is contained by one.
/// Events targeted at descendants of disabled controls are suppressed as a
/// unit; otherwise a nested decorative element could still activate the
/// disabled control's enabled ancestor or leak pointer events to consumers.
pub(crate) fn is_within_disabled_control(view: MountedDom<'_>, start: u32) -> bool {
    let mut current = Some(start);
    while let Some(idx) = current {
        if control_kind(view, idx).is_some() && view.is_disabled(idx) {
            return true;
        }
        current = view.parent(idx);
    }
    false
}

/// Absolute layout rect of a node in canvas space, including every ancestor's
/// child scroll offset through the shared paint/hit-test coordinate path.
pub(super) fn absolute_layout_rect(state: &MountedUiInstance, idx: u32) -> Option<LayoutResult> {
    state.layout_rect(idx)
}

// ---------------------------------------------------------------------------
// Slider
// ---------------------------------------------------------------------------

fn parse_value_f32(view: MountedDom<'_>, idx: u32, name: &str, default: f32) -> f32 {
    view.value(idx, name)
        .and_then(acacia_ui_controls::parse_value)
        .unwrap_or(default)
}

/// The slider's `(min, max)` range, defaulting to `0.0..=1.0` to match the C#
/// `Slider` control. A `max` below `min` collapses to a zero-width range.
pub(crate) fn slider_range(view: MountedDom<'_>, idx: u32) -> (f32, f32) {
    let min = parse_value_f32(view, idx, "min", 0.0);
    let max = parse_value_f32(view, idx, "max", 1.0);
    acacia_ui_controls::normalize(min, max)
}

/// The slider's current value, clamped into its range. Absent `value` reads as
/// `min`.
pub(crate) fn slider_value(view: MountedDom<'_>, idx: u32) -> f32 {
    let (min, max) = slider_range(view, idx);
    parse_value_f32(view, idx, "value", min).clamp(min, max)
}

/// The slider's fill fraction in `0.0..=1.0`.
pub(super) fn slider_fraction(view: MountedDom<'_>, idx: u32) -> f32 {
    let (min, max) = slider_range(view, idx);
    acacia_ui_controls::fraction_of_value(min, max, slider_value(view, idx))
}

/// Stream a computed slider value into the `value` attribute in canonical form,
/// repainting only when the byte-identical text actually changes. The single
/// write path shared by the pointer and keyboard drivers.
///
/// Reports the value it wrote, and `None` when the slider already held it, so a
/// caller publishes one change action per actual change rather than one per
/// frame the pointer is held still.
fn write_slider_value(state: &mut MountedUiInstance, idx: u32, value: f32) -> Option<f32> {
    let formatted = acacia_ui_controls::format_canonical(value);
    if !state.set_value_at(idx, "value", &formatted) {
        return None;
    }
    state.mark_dirty(idx, DirtyFlags::PAINT_DIRTY);
    Some(value)
}

/// Map a pointer x (canvas space) onto the slider track and write the resulting
/// clamped value back to the `value` attribute. Pointer positions outside the
/// track clamp to `min`/`max`, which is what gives click-on-track and
/// drag-past-the-edge their expected behaviour.
pub(super) fn set_slider_value_from_pointer(
    state: &mut MountedUiInstance,
    idx: u32,
    pointer_x: f32,
) -> Option<f32> {
    let rect = absolute_layout_rect(state, idx)?;
    let (min, max) = slider_range(state.view(), idx);
    let value =
        acacia_ui_controls::value_from_pointer(pointer_x, rect.x, rect.width, 0.0, min, max);
    write_slider_value(state, idx, value)
}

/// Set a slider's value directly, clamped into its range, through the same
/// write a pointer drag and a keyboard step end in. Reports the value it wrote,
/// and `None` when the slider already held it.
pub(crate) fn set_slider_value(state: &mut MountedUiInstance, idx: u32, value: f32) -> Option<f32> {
    let (min, max) = slider_range(state.view(), idx);
    write_slider_value(state, idx, value.clamp(min, max))
}

/// Nudge a focused slider's value by a keyboard step and write the clamped
/// result back through the same streaming path as the pointer driver.
pub(super) fn step_slider_value(
    state: &mut MountedUiInstance,
    idx: u32,
    op: acacia_ui_controls::StepOp,
) -> Option<f32> {
    let view = state.view();
    let (min, max) = slider_range(view, idx);
    let stepped = acacia_ui_controls::step_value(slider_value(view, idx), min, max, op);
    write_slider_value(state, idx, stepped)
}

// ---------------------------------------------------------------------------
// Toggle
// ---------------------------------------------------------------------------

/// Flip a two-state control, reporting what it now holds.
///
/// `STYLE_DIRTY` alongside the repaint re-resolves styles so a
/// `.toggle:checked` rule applies immediately, and it fans out to descendants so
/// a `:checked` rule targeting inner parts restyles too. The write is
/// runtime-only: the authored markup is never rewritten.
pub(crate) fn toggle_checked(state: &mut MountedUiInstance, control: u32) -> bool {
    let checked = !state.is_checked(control);
    set_checked(state, control, checked);
    checked
}

/// Put a two-state control into `checked`, reporting whether it changed. The
/// write a flip and a presentation write both end in.
pub(crate) fn set_checked(state: &mut MountedUiInstance, control: u32, checked: bool) -> bool {
    if state.is_checked(control) == checked {
        return false;
    }
    state.set_value_at(control, "checked", if checked { "true" } else { "false" });
    state.mark_dirty(control, DirtyFlags::STYLE_DIRTY | DirtyFlags::PAINT_DIRTY);
    true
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

/// The caret a pointer at `position` names inside `control`, in that canvas's
/// coordinates.
///
/// The point is moved into the shape's own coordinates first -- past the
/// control's box and the alignment offset it painted the line at -- so the
/// caret lands on the cluster edge the click looked like it landed on. A field
/// with nothing shaped, empty or showing only its placeholder, has exactly one
/// caret position.
pub(super) fn text_input_hit(
    state: &MountedUiInstance,
    control: u32,
    position: [f32; 2],
) -> Option<TextHit> {
    let layout = state.layout_rect(control)?;
    let Some((shaped, text)) = text_input_shape(state, control) else {
        return Some(TextHit {
            offset: 0,
            affinity: TextAffinity::Downstream,
        });
    };
    let line_width = shaped.lines.first().map(shaped_line_width).unwrap_or(0.0);
    let origin_x =
        layout.x + text_align_offset_x(state.style(control).text_align, layout.width, line_width);
    Some(shaped.hit_test(text, [position[0] - origin_x, position[1] - layout.y]))
}

/// The shape a text input's caret addresses and the source text it was shaped
/// from: the display text derived under the control's own node index, or `None`
/// while the field holds nothing the caret can address.
///
/// A placeholder is displayed rather than held, so a field showing one is shaped
/// but has no text to place a caret in.
fn text_input_shape<'a>(
    state: &'a MountedUiInstance,
    control: u32,
) -> Option<(&'a ShapedText, &'a str)> {
    if placeholder_display_text(state.view(), control).is_some() {
        return None;
    }
    let shaped = state.shaped_text.get(&control)?;
    let key = state.shaped_text_keys.get(&control)?;
    Some((shaped, key.text.as_str()))
}

/// The line box a text input paints its text in, in the coordinates its own box
/// is laid out in.
struct TextInputLine {
    /// Where the shaped line starts: past the control's box and the offset its
    /// alignment painted the line at.
    origin_x: f32,
    /// Top of the line box. The caret and the selection highlight stand in the
    /// box, not on the baseline the glyphs sit on.
    top: f32,
    height: f32,
}

fn text_input_line(
    layout: &LayoutResult,
    align: TextAlign,
    font_size: f32,
    shaped: Option<&ShapedText>,
) -> TextInputLine {
    let first = shaped.and_then(|shaped| shaped.lines.first());
    let line_width = first.map(shaped_line_width).unwrap_or(0.0);
    let origin_x = layout.x + text_align_offset_x(align, layout.width, line_width);
    match first {
        Some(line) => TextInputLine {
            origin_x,
            top: layout.y + line.top,
            height: line.line_height.max(1.0),
        },
        // Nothing shaped: an empty field still carries a caret, and it stands
        // centred where one line of its own text would have.
        None => {
            let height = font_size.max(1.0);
            TextInputLine {
                origin_x,
                top: layout.y + ((layout.height - height) * 0.5).max(0.0),
                height,
            }
        }
    }
}

fn text_input_caret(
    line: &TextInputLine,
    shaped: Option<&ShapedText>,
    text: &str,
    caret: usize,
) -> LayoutResult {
    LayoutResult {
        x: line.origin_x + caret_offset_x(shaped, text, caret),
        y: line.top,
        width: CARET_WIDTH,
        height: line.height,
    }
}

/// The caret `control` paints right now, in that canvas's coordinates, or
/// `None` when it is not a laid out text input.
///
/// This is the same rectangle the field draws, so whatever is placed against it
/// -- the platform's candidate window among them -- stands where the caret the
/// user sees does. While an input method is composing, the caret it reports
/// inside its preedit is the one that counts.
pub(super) fn text_input_caret_rect(
    state: &MountedUiInstance,
    control: u32,
) -> Option<LayoutResult> {
    if !is_text_input(state.view(), control) {
        return None;
    }
    let layout = state.layout_rect(control)?;
    let style = state.style(control);
    let (shaped, text) = match text_input_shape(state, control) {
        Some((shaped, text)) => (Some(shaped), text),
        None => (None, ""),
    };
    let line = text_input_line(&layout, style.text_align, style.font_size, shaped);
    let field = state.text_field(control);
    let selection = field.map_or_else(TextSelection::default, TextFieldState::selection);
    let caret = field.and_then(TextFieldState::composition).map_or_else(
        || selection.caret(),
        |active| active.display_caret(selection.range().start),
    );
    Some(text_input_caret(&line, shaped, text, caret))
}

// ---------------------------------------------------------------------------
// Derived control display text
// ---------------------------------------------------------------------------

/// Whether this node is a text input, the only control with display text that
/// is derived rather than stored as an ordered text child.
pub(super) fn is_text_input(view: MountedDom<'_>, idx: u32) -> bool {
    control_kind(view, idx) == Some(ControlKind::TextInput)
}

/// The placeholder a text input displays right now, or `None` when it holds a
/// committed value, carries an IME preedit, or authored no `placeholder`.
///
/// This is derived per frame from state that already exists -- the ordered text
/// children that hold the committed value, and the uncommitted composition --
/// so the hint never enters the document, the control value, or the text a
/// script reads back through `direct_text_content`.
pub(crate) fn placeholder_display_text<'a>(view: MountedDom<'a>, idx: u32) -> Option<&'a str> {
    if !is_text_input(view, idx) {
        return None;
    }
    let value = view.direct_text_content(idx).unwrap_or_default();
    acacia_ui_controls::placeholder_display(
        view.value(idx, "placeholder").unwrap_or_default(),
        &value,
        view.preedit(idx),
    )
}

/// The display text a text input derives instead of storing in the DOM: the IME
/// preedit while composing, the committed value once the field holds one, and
/// the placeholder only while it holds neither.
///
/// `<input>` is an empty element, so a field's value is never an authored text
/// run a parent paints for it -- it is written onto the element itself and has
/// to be derived here to be shaped at all. `None` means the element paints the
/// text children it was authored with, which is what every other element does.
pub(super) fn control_display_text(state: &MountedUiInstance, idx: u32) -> Option<String> {
    let view = state.view();
    if !is_text_input(view, idx) {
        return None;
    }
    let committed = view.direct_text_content(idx).unwrap_or_default();
    if let Some(field) = state.text_field(idx) {
        if let Some(composition) = field.composition() {
            // The preedit displays over what the field has selected, which is
            // the text the composition replaces when it commits.
            return Some(composition.display_text(&committed, field.selection().range()));
        }
    }
    if !committed.is_empty() {
        return Some(committed);
    }
    placeholder_display_text(view, idx).map(str::to_owned)
}

/// Drop the derived shape stored under a control's own node index. Called when
/// the derived text disappears -- a composition commits or cancels, or a value
/// arrives and takes the field's display back from its placeholder.
pub(super) fn remove_control_display_shape(state: &mut MountedUiInstance, control: u32) {
    state.shaped_text.remove(&control);
    state.shaped_text_keys.remove(&control);
    state.shaped_text_atlas_keys.remove(&control);
}

/// The muted colour a derived placeholder paints with: the field's own text
/// colour at reduced alpha, so the hint follows the authored palette without a
/// second colour model.
pub(super) fn placeholder_color(style: &ComputedStyle) -> Color {
    Color {
        a: style.color.a * PLACEHOLDER_ALPHA,
        ..style.color
    }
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
    view: MountedDom<'_>,
    idx: u32,
    layout: &LayoutResult,
    text_input: TextInputPaintState<'_>,
    opacity: f32,
) {
    let style = view.style(idx);
    match control_kind(view, idx) {
        Some(ControlKind::Toggle) if view.is_checked(idx) => {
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
            let fraction = slider_fraction(view, idx);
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
            let line = text_input_line(layout, style.text_align, style.font_size, shaped);
            let color = style.color;
            let alpha = if color.a > 0.0 { color.a } else { 1.0 };
            // Selected text reads through a translucent fill drawn before the
            // glyphs. It shares the caret's line box rather than the shape's own
            // line tops, so highlight and caret stand in one place. While an
            // input method is composing, what is highlighted is the clause it
            // has selected inside its own preedit. A `::selection` rule that
            // declared a background replaces the runtime's own; one that did
            // not leaves it, because a fill nobody wrote is no fill at all.
            let highlight = view.nodes[idx as usize]
                .selection_style
                .and_then(|selection| selection.background)
                .map_or(SELECTION_FILL, |fill| [fill.r, fill.g, fill.b, fill.a]);
            if let Some(shaped) = shaped {
                for rect in shaped.selection_rects(text_input.text, text_input.selection.clone()) {
                    geo.control_rects.push(fill_rect(
                        line.origin_x + rect.x,
                        line.top,
                        rect.width,
                        line.height,
                        scale_alpha(highlight, opacity),
                    ));
                }
            }
            // Uncommitted text is underlined for its whole length, which is how
            // a preedit reads as text the input method still holds.
            if let Some(range) = text_input.composition_range {
                let start = caret_offset_x(shaped, text_input.text, range.start);
                let end = caret_offset_x(shaped, text_input.text, range.end);
                geo.control_rects.push(fill_rect(
                    line.origin_x + start.min(end),
                    line.top + line.height - 2.0,
                    (end - start).abs().max(CARET_WIDTH),
                    1.0,
                    scale_alpha([color.r, color.g, color.b, alpha * 0.65], opacity),
                ));
            }
            let caret = text_input_caret(&line, shaped, text_input.text, text_input.caret);
            geo.control_rects.push(fill_rect(
                caret.x,
                caret.y,
                caret.width,
                caret.height,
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
