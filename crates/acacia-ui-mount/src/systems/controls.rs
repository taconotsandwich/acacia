//! Native control interaction: the pointer/keyboard behaviour and rendered
//! decoration for `<input type="checkbox">`, `<input type="range">`, `<input>`,
//! and `<button>` controls.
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

pub mod calendar;
pub mod color;
pub mod date_field;
pub mod date_time;
pub mod field;
pub mod field_edit;
pub mod field_scroll;
pub mod field_variant;
pub mod file;
pub mod form;
use field::text_input_shape;
pub use field::{
    caret_offset_x, display_caret, is_text_input, placeholder_color, placeholder_display_text, text_input_caret_rect,
    text_input_hit, vertical_text_hit,
};
pub(crate) use field::{
    control_display_ranges, control_display_text, remove_control_display_shape, text_input_caret, text_input_layout,
    text_input_line, text_origin_x,
};
pub mod label;
mod number;
pub mod parts;
pub mod picker;
pub mod progress;
pub mod select;
pub(crate) use number::control_range;
pub(crate) use number::slider_fraction;
pub use number::{control_value, set_control_value};
pub use number::{set_slider_value_from_pointer, step_slider_value};
pub use parts::{ControlPartBox, control_part_boxes, slider_thumb_rect};
pub mod panels;
pub mod radio;
pub mod split;

use acacia_core::{Color, Entity, Rect};
use acacia_ecs::World;
use acacia_text::TextAlign;
use acacia_text::{ShapedLine, ShapedText, TextAffinity, TextHit};
use acacia_text::{TextFieldPolicy, TextFieldState, TextInputFilter, TextSelection};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::UIRectInstance;
use acacia_ui_style::{Appearance, ComputedStyle};

use crate::ecs_dom::{UITreeView, UIWorldViews};
use crate::geometry_cache::NodeGeometry;
use crate::mounted::MountedUIInstance;

/// Accent fill for a checked toggle and the played portion of a slider track.
/// Matches the authoring button accent (`#2f6fed`).
const CONTROL_ACCENT: [f32; 4] = [0.184, 0.435, 0.929, 1.0];

pub(super) fn control_accent(style: &acacia_ui_style::ComputedStyle) -> [f32; 4] {
    style
        .accent_color
        .authored()
        .map_or(CONTROL_ACCENT, |color| [color.r(), color.g(), color.b(), color.a()])
}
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
pub struct TextInputPaintState<'a> {
    pub shaped: Option<&'a ShapedText>,
    /// The displayed line may be a placeholder while the editable value is
    /// empty. It still supplies the baseline the painted caret moves with.
    pub display_shaped: Option<&'a ShapedText>,
    pub text: &'a str,
    pub focused: bool,
    pub caret: usize,
    /// Whether the caret is in the shown half of its blink.
    pub caret_shown: bool,
    /// Selected bytes of the displayed text, empty for a plain caret.
    pub selection: std::ops::Range<usize>,
    pub composition_range: Option<std::ops::Range<usize>>,
    /// Where the field shows its text ([`crate::systems::coordinates::field_clip_rect`]):
    /// the selection and the preedit underline of text scrolled past it are
    /// not drawn. `None` clips nothing.
    pub clip: Option<Rect>,
}

/// The interactive control kinds recognised by the native input path, mapping
/// HTML `<input type="checkbox|radio|range">` variants, text inputs,
/// `<button>`, `<select>`, `<option>`, `<acacia-tab>`, and `<details>` disclosures.
///
/// `<progress>` only reports without taking input, which is what this
/// classification decides.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ControlKind {
    Button,
    Toggle,
    Radio,
    Slider,
    TextInput,
    Select,
    Option,
    Tab,
    Disclosure,
    SplitView,
    /// `<input type=color>`.
    Color,
    /// `<input type=date|month|week|time|datetime-local>`.
    DateTime,
    /// `<input type=file>`.
    File,
}

impl ControlKind {
    /// Whether this control is on or off. The two differ in what turning one on
    /// does to its neighbours, not in what it holds.
    pub(crate) fn is_two_state(self) -> bool {
        matches!(self, Self::Toggle | Self::Radio)
    }
}

/// The control an `<input>` of `input_type` is (HTML §4.10.5.1). A hidden input
/// is no control at all, and the three button types are buttons. A type the
/// engine does not implement keeps the text state HTML falls back to.
fn input_control_kind(input_type: Option<&str>) -> Option<ControlKind> {
    let kind = input_type.unwrap_or_default();
    let is = |name: &str| kind.eq_ignore_ascii_case(name);
    if is("hidden") {
        None
    } else if is("checkbox") {
        Some(ControlKind::Toggle)
    } else if is("radio") {
        Some(ControlKind::Radio)
    } else if is("range") {
        Some(ControlKind::Slider)
    } else if is("button") || is("submit") || is("reset") {
        Some(ControlKind::Button)
    } else if is("color") {
        Some(ControlKind::Color)
    } else if is("file") {
        Some(ControlKind::File)
    } else if date_time::DateKind::of_type(kind).is_some() {
        Some(ControlKind::DateTime)
    } else {
        Some(ControlKind::TextInput)
    }
}

/// The label an `<input type="button|submit|reset">` shows: its `value`, or
/// for a submit or reset button that has none the default HTML gives it
/// (§4.10.5.1.18, §4.10.5.1.20). `None` for any other element, and for a
/// label with no text.
pub(crate) fn input_button_label<'a>(view: UITreeView<'a, '_>, idx: Entity) -> Option<&'a str> {
    if view.tag(idx) != "input" {
        return None;
    }
    let kind = view.value(idx, "type")?;
    let default = if kind.eq_ignore_ascii_case("submit") {
        "Submit"
    } else if kind.eq_ignore_ascii_case("reset") {
        "Reset"
    } else if kind.eq_ignore_ascii_case("button") {
        ""
    } else {
        return None;
    };
    Some(view.value(idx, "value").unwrap_or(default)).filter(|label| !label.is_empty())
}

/// Whether `idx` is a link: an `<a>` with an `href` (HTML §4.6.1). A link
/// takes focus and activates on Enter, and nothing here navigates: activation
/// reports `click` for whatever handles it.
pub fn is_link(view: UITreeView<'_, '_>, idx: Entity) -> bool {
    view.tag(idx) == "a" && view.value(idx, "href").is_some()
}

/// Classify a mounted node as an interactive control, or `None` for a plain
/// element.
pub fn control_kind(view: UITreeView<'_, '_>, idx: Entity) -> Option<ControlKind> {
    match view.tag(idx) {
        "acacia-tab" if panels::tabs_owner(view, idx).is_some() => Some(ControlKind::Tab),
        "summary" if panels::details_owner(view, idx).is_some() => Some(ControlKind::Disclosure),
        // The button a select was written with is the select's face, not a
        // control of its own: pressing it reaches the select.
        "button" if view.parent(idx).and_then(|parent| select::button(view, parent)) == Some(idx) => None,
        "button" => Some(ControlKind::Button),
        "input" => input_control_kind(view.value(idx, "type")),
        "textarea" => Some(ControlKind::TextInput),
        "select" => Some(ControlKind::Select),
        "option" => Some(ControlKind::Option),
        "acacia-split-view" => Some(ControlKind::SplitView),
        _ => None,
    }
}

/// Give each select and picking input among `nodes` its first value and face.
pub(crate) fn initialize_values(world: &mut World, state: &mut MountedUIInstance, nodes: &[Entity]) {
    let (selects, inputs) = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        let selects: Vec<Entity> = nodes
            .iter()
            .copied()
            .filter(|&node| select::is_select(view, node))
            .collect();
        let inputs: Vec<Entity> = nodes
            .iter()
            .copied()
            .filter(|&node| picker::needs_initializing(view, node))
            .collect();
        (selects, inputs)
    };
    for select in selects {
        select::initialize(world, state, select);
    }
    for input in inputs {
        picker::initialize(world, state, input);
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
pub fn text_field_policy(view: UITreeView<'_, '_>, state: &MountedUIInstance, idx: Entity) -> TextFieldPolicy {
    TextFieldPolicy {
        read_only: state.text_slot_of(idx).is_none()
            || matches!(view.value(idx, "readonly"), Some(value) if value != "false"),
        secret: field_variant::is_password(view, idx),
        multiline: field_variant::is_multiline(view, idx),
        // `inputmode` only hints which keyboard to show (HTML §6.8.6); what
        // a field accepts is its type's.
        filter: if field_variant::is_numeric(view, idx) {
            TextInputFilter::Decimal
        } else {
            TextInputFilter::Unrestricted
        },
        // As in HTML, a limit that is no count of characters sets none.
        max_length: view.value(idx, "maxlength").and_then(|value| value.trim().parse().ok()),
    }
}

/// Whether `idx` declares a non-empty `command` or `commandfor` attribute
/// (authored or written at runtime).
pub(crate) fn has_command_attribute(view: UITreeView<'_, '_>, idx: Entity) -> bool {
    view.value(idx, "command").is_some_and(|v| !v.trim().is_empty())
        || view.value(idx, "commandfor").is_some_and(|v| !v.trim().is_empty())
}

/// Walk from `start` up through ancestors to the nearest activatable element
/// (self included): an interactive control (`<button>`, `<input>`, `<select>`,
/// `<option>`, `<textarea>`, `<acacia-tab>`, `<summary>`) or an element with
/// `command`, `commandfor`, or `acacia-osk-key`.
///
/// A split view holds its panes rather than being made of them, so the walk
/// stops if it reaches one from inside.
pub fn nearest_activatable_ancestor(view: UITreeView<'_, '_>, start: Entity) -> Option<Entity> {
    let mut current = Some(start);
    while let Some(idx) = current {
        match control_kind(view, idx) {
            Some(ControlKind::SplitView) if idx != start => return None,
            Some(_) => return Some(idx),
            None => {}
        }
        if has_command_attribute(view, idx) || view.value(idx, "acacia-osk-key").is_some_and(|v| !v.trim().is_empty()) {
            return Some(idx);
        }
        current = view.parent(idx);
    }
    None
}

/// Walk from `start` up through ancestors to the nearest enabled interactive
/// control (self included). A disabled control is skipped so it does not
/// respond to input; an enabled control ancestor may still handle the event.
///
/// A split view holds its panes rather than being made of them, so the walk
/// stops at one it reaches from inside: what a pane holds is no part of it,
/// and a press there is no press on its handle.
pub fn nearest_interactive_control(view: UITreeView<'_, '_>, start: Entity) -> Option<Entity> {
    let mut current = Some(start);
    while let Some(idx) = current {
        match control_kind(view, idx) {
            Some(ControlKind::SplitView) if idx != start => return None,
            Some(_) if !view.is_disabled(idx) => return Some(idx),
            _ => {}
        }
        current = view.parent(idx);
    }
    None
}

/// Whether `start` is a disabled native control or is contained by one.
/// Events targeted at descendants of disabled controls are suppressed as a
/// unit; otherwise a nested decorative element could still activate the
/// disabled control's enabled ancestor or leak pointer events to consumers.
pub fn is_within_disabled_control(view: UITreeView<'_, '_>, start: Entity) -> bool {
    let mut current = Some(start);
    while let Some(idx) = current {
        if (control_kind(view, idx).is_some()
            || matches!(view.tag(idx), "fieldset" | "optgroup" | "acacia-tabs" | "details"))
            && view.is_disabled(idx)
        {
            return true;
        }
        current = view.parent(idx);
    }
    false
}

/// Absolute layout rect of a node in canvas space, including every ancestor's
/// child scroll offset through the shared paint/hit-test coordinate path.
pub fn absolute_layout_rect(world: &World, state: &MountedUIInstance, idx: Entity) -> Option<Rect> {
    state.layout_rect(world, idx)
}

// ---------------------------------------------------------------------------
// Slider
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Two-state controls
// ---------------------------------------------------------------------------

/// Flip a two-state control, reporting what it now holds.
///
/// `STYLE_DIRTY` alongside the repaint re-resolves styles so a
/// `.toggle:checked` rule applies immediately, and it fans out to descendants so
/// a `:checked` rule targeting inner parts restyles too. The write is
/// runtime-only: the authored markup is never rewritten.
pub fn toggle_checked(world: &mut World, state: &mut MountedUIInstance, control: Entity) -> bool {
    let checked = !state.is_checked(world, control);
    set_checked(world, state, control, checked);
    checked
}

/// Put a two-state control into `checked`, reporting whether it changed. The
/// write a flip, a press on a radio and a presentation write all end in.
///
/// Turning a radio on is what turns its group off, so the same write clears
/// every other member of the group it belongs to. Doing it here rather than in
/// the press path is what keeps a group with one answer whichever surface wrote
/// it -- a click, a script, or a bound property.
pub fn set_checked(world: &mut World, state: &mut MountedUIInstance, control: Entity, checked: bool) -> bool {
    let mut changed = state.is_checked(world, control) != checked;
    if changed {
        write_checked(world, state, control, checked);
    }
    let radio_members = if checked {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        if control_kind(view, control) == Some(ControlKind::Radio) {
            Some(radio::members(view, control))
        } else {
            None
        }
    } else {
        None
    };
    if let Some(members) = radio_members {
        for member in members {
            if member != control && state.is_checked(world, member) {
                write_checked(world, state, member, false);
                changed = true;
            }
        }
    }
    changed
}

/// Write one control's checked state and mark what it costs. `:checked`
/// decides which rules match it, so the change restyles as well as repaints.
fn write_checked(world: &mut World, state: &mut MountedUIInstance, control: Entity, checked: bool) {
    state.set_value_slot(world, control, "checked", if checked { "true" } else { "false" });
    state.mark_dirty_slot(world, control, DirtyFlags::STYLE_DIRTY | DirtyFlags::PAINT_DIRTY);
}

/// Select `radio` in the group the author wrote it into, reporting the element
/// the change is addressed to and the value the group now holds. `None` when
/// the press changes nothing.
pub fn select_radio(world: &mut World, state: &mut MountedUIInstance, radio: Entity) -> Option<(Entity, String)> {
    radio::select(world, state, radio)
}

// ---------------------------------------------------------------------------
// Text editing
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

fn fill_rect(x: f32, y: f32, width: f32, height: f32, color: [f32; 4]) -> UIRectInstance {
    UIRectInstance::solid([x, y], [width, height], color)
}

pub(crate) fn shaped_line_width(line: &ShapedLine) -> f32 {
    line.glyphs
        .iter()
        .map(|glyph| glyph.layout_x + glyph.advance_width)
        .fold(0.0f32, f32::max)
}

pub(crate) fn text_align_offset_x(align: TextAlign, layout_width: f32, line_width: f32) -> f32 {
    let remaining = (layout_width - line_width).max(0.0);
    match align {
        TextAlign::Center => remaining * 0.5,
        TextAlign::Right => remaining,
        TextAlign::Left | TextAlign::Justify => 0.0,
    }
}

/// Append a control's state-dependent decoration to its cached node geometry:
/// the accent fill a checked toggle or radio shows, the groove, fill and thumb
/// of a slider, the caret for a focused text input, the track a progress bar
/// reports with, the marker of a `summary` and the checkmark of an option.
/// `opacity` multiplies the appended alpha so the decoration inherits the
/// node's opacity exactly as the base geometry does.
pub fn append_control_parts(
    geo: &mut NodeGeometry,
    view: UITreeView<'_, '_>,
    idx: Entity,
    layout: &Rect,
    text_layout: &Rect,
    text_input: TextInputPaintState<'_>,
    opacity: f32,
) {
    let style = view.style(idx);
    let kind = control_kind(view, idx);
    // A disclosure marker, an option's checkmark, a sort indicator and a tree
    // row's expander are no control artwork: `appearance` leaves them alone,
    // as it leaves a list marker.
    match kind {
        Some(ControlKind::Disclosure) => panels::append_marker(geo, view, idx, text_layout, opacity),
        Some(ControlKind::Option) => select::append_checkmark(geo, view, idx, text_layout, opacity),
        _ => {}
    }
    if let Some(ascending) = view.table_sort(idx) {
        let color = paint_color(
            [style.color.r(), style.color.g(), style.color.b(), style.color.a()],
            opacity,
        );
        for step in 0..4 {
            let width = 1.0 + step as f32 * 2.0;
            let y = layout.y()
                + layout.height() * 0.5
                + if ascending {
                    step as f32 - 2.0
                } else {
                    2.0 - step as f32
                };
            geo.control_rects.push(fill_rect(
                layout.x() + layout.width() - 9.0 - width * 0.5,
                y,
                width,
                1.0,
                color,
            ));
        }
    }
    if let Some(expanded) = view.item_expanded(idx) {
        let color = paint_color(
            [style.color.r(), style.color.g(), style.color.b(), style.color.a()],
            opacity,
        );
        geo.control_rects.push(fill_rect(
            layout.x() + 4.0,
            layout.y() + layout.height() * 0.5 - 1.0,
            8.0,
            2.0,
            color,
        ));
        if !expanded {
            geo.control_rects.push(fill_rect(
                layout.x() + 7.0,
                layout.y() + layout.height() * 0.5 - 4.0,
                2.0,
                8.0,
                color,
            ));
        }
    }
    // Authored controls supply their own artwork; text editing always paints
    // the selection, composition and caret that make its input state visible.
    if style.appearance == Appearance::None && !matches!(kind, Some(ControlKind::TextInput | ControlKind::DateTime)) {
        return;
    }
    if let Some(clear) = field_variant::search_clear_rect(view, idx, layout) {
        let color = paint_color(
            [style.color.r(), style.color.g(), style.color.b(), style.color.a()],
            opacity,
        );
        let size = clear.width() * 0.4;
        for position in 0..7 {
            let offset = (position as f32 / 6.0 - 0.5) * size;
            for direction in [-1.0, 1.0] {
                geo.control_rects.push(fill_rect(
                    clear.x() + clear.width() * 0.5 + offset - 1.0,
                    clear.y() + clear.height() * 0.5 + offset * direction - 1.0,
                    2.0,
                    2.0,
                    color,
                ));
            }
        }
    }
    match kind {
        Some(ControlKind::Select) => select::append_parts(geo, view, idx, layout, opacity),
        Some(ControlKind::Toggle) => parts::append_checkbox_mark(geo, view, idx, layout, text_layout, opacity),
        Some(ControlKind::Radio) => {}
        Some(ControlKind::Slider) => {}
        Some(ControlKind::DateTime) => {
            date_field::append_parts(geo, view, idx, layout, text_layout, &text_input, opacity)
        }
        Some(ControlKind::TextInput) if text_input.focused => {
            let layout = text_layout;
            let shaped = text_input.shaped;
            let baseline_shaped = shaped.or(text_input.display_shaped);
            let line_height = view.line_height(style, style.font_size);
            let line = text_input_line(layout, style.text_align, line_height, shaped);
            let mut push_text_rect = |rect: UIRectInstance, top: f32, clip: Option<&Rect>| {
                let Some(rect) = clip_rect(rect, clip) else {
                    return;
                };
                let baseline = baseline_shaped
                    .and_then(|shaped| {
                        shaped
                            .lines
                            .iter()
                            .min_by(|a, b| (a.top - top).abs().total_cmp(&(b.top - top).abs()))
                    })
                    .map(|line| layout.y() + line.y);
                if let Some(baseline) = baseline {
                    geo.control_rect_baselines.insert(geo.control_rects.len(), baseline);
                }
                geo.control_rects.push(rect);
            };
            let color = style.color;
            let alpha = if color.a() > 0.0 { color.a() } else { 1.0 };
            // Selected text reads through a translucent fill drawn before the
            // glyphs. It shares the caret's line box rather than the shape's own
            // line tops, so highlight and caret stand in one place. While an
            // input method is composing, what is highlighted is the clause it
            // has selected inside its own preedit. A `::selection` rule that
            // declared a background replaces the runtime's own; one that did
            // not leaves it, because a fill nobody wrote is no fill at all.
            let highlight = view
                .style_component(idx)
                .and_then(|s| s.selection_style)
                .and_then(|selection| selection.background)
                .map_or(SELECTION_FILL, |fill| [fill.r(), fill.g(), fill.b(), fill.a()]);
            if let Some(shaped) = shaped {
                for rect in shaped.selection_rects(text_input.text, text_input.selection.clone()) {
                    push_text_rect(
                        fill_rect(
                            text_origin_x(layout, style.text_align, shaped, rect.y()) + rect.x(),
                            layout.y() + rect.y(),
                            rect.width(),
                            rect.height(),
                            paint_color(highlight, opacity),
                        ),
                        rect.y(),
                        text_input.clip.as_ref(),
                    );
                }
            }
            // Slint draws no caret over selected text, and a caret between
            // blinks is not drawn either. A preedit keeps its caret, which
            // marks where the input method is composing.
            let selecting = text_input.composition_range.is_none() && !text_input.selection.is_empty();
            // Uncommitted text is underlined for its whole length, which is how
            // a preedit reads as text the input method still holds.
            if let Some(range) = text_input.composition_range
                && let Some(shaped) = shaped
            {
                for rect in shaped.selection_rects(text_input.text, range) {
                    push_text_rect(
                        fill_rect(
                            text_origin_x(layout, style.text_align, shaped, rect.y()) + rect.x(),
                            layout.y() + rect.y() + rect.height() - 2.0,
                            rect.width().max(CARET_WIDTH),
                            1.0,
                            paint_color([color.r(), color.g(), color.b(), alpha * 0.65], opacity),
                        ),
                        rect.y(),
                        text_input.clip.as_ref(),
                    );
                }
            }
            // The caret is left unclipped: the scroll keeps it in the field, and
            // at the end of a right-aligned line it stands just past the box.
            if text_input.caret_shown && !selecting {
                let caret = text_input_caret(&line, shaped, text_input.text, text_input.caret);
                push_text_rect(
                    fill_rect(
                        caret.x(),
                        caret.y(),
                        caret.width(),
                        caret.height(),
                        paint_color([color.r(), color.g(), color.b(), alpha], opacity),
                    ),
                    caret.y() - layout.y(),
                    None,
                );
            }
        }
        _ => {}
    }
}

/// The part of `rect` inside `clip`, or `None` when none of it is.
///
/// An edge the clip does not cut keeps the value it came with: the size
/// taken back off a fractional position could come out a unit in the last
/// place away from the size the rect was given.
fn clip_rect(mut rect: UIRectInstance, clip: Option<&Rect>) -> Option<UIRectInstance> {
    let Some(clip) = clip else {
        return Some(rect);
    };
    for (axis, [low, extent]) in [[clip.x(), clip.width()], [clip.y(), clip.height()]]
        .into_iter()
        .enumerate()
    {
        let (start, length) = (rect.position[axis], rect.size[axis]);
        let near = start.max(low);
        let far = (start + length).min(low + extent);
        if far <= near {
            return None;
        }
        if near != start || far != start + length {
            rect.position[axis] = near;
            rect.size[axis] = far - near;
        }
    }
    Some(rect)
}

fn paint_color(mut color: [f32; 4], opacity: f32) -> [f32; 4] {
    color[3] *= opacity;
    acacia_ui_paint::srgb_to_linear(color)
}

#[cfg(test)]
#[path = "../tests/systems/controls/mod.rs"]
mod tests;
