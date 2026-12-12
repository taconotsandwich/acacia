use super::absolute_layout_rect;
use crate::mounted::{MountedDom, MountedUiInstance};
use acacia_ui_layout::DirtyFlags;

fn parse_value_f32(view: MountedDom<'_>, idx: u32, name: &str, default: f32) -> f32 {
    view.value(idx, name)
        .and_then(acacia_ui_controls::parse_value)
        .unwrap_or(default)
}

/// An attribute-driven control's `(min, max)` range: `-f32::MAX..=f32::MAX`
/// for numeric text fields, `0.0..=100.0` for `<input type="range">` per HTML,
/// and `0.0..=1.0` otherwise. A `max` below `min` collapses to a zero-width
/// range.
pub(crate) fn control_range(view: MountedDom<'_>, idx: u32) -> (f32, f32) {
    if super::progress::is_progress(view, idx) {
        return (0.0, super::progress::max(view, idx));
    }
    let (default_min, default_max) = if super::field_variant::is_numeric(view, idx) {
        (-f32::MAX, f32::MAX)
    } else if super::control_kind(view, idx) == Some(super::ControlKind::Slider) {
        (0.0, 100.0)
    } else {
        (0.0, 1.0)
    };
    let min = parse_value_f32(view, idx, "min", default_min);
    let max = parse_value_f32(view, idx, "max", default_max);
    let (min, max) = acacia_ui_controls::normalize(min, max);
    if super::split::is_split(view, idx) {
        (min.clamp(0.0, 1.0), max.clamp(0.0, 1.0))
    } else {
        (min, max)
    }
}

/// An attribute-driven control's current value, clamped into its range. Absent
/// `value` reads as the midpoint `(min + max) * 0.5` for `<input type="range">`,
/// `0.5` for split views, `0.0` for numeric text inputs and indeterminate
/// `<progress>`, and `min` otherwise. A range input's value then lands on its
/// step, as [`sanitize_slider_value`] says.
pub fn control_value(view: MountedDom<'_>, idx: u32) -> f32 {
    if super::progress::is_progress(view, idx) {
        return super::progress::value(view, idx).unwrap_or(0.0);
    }
    let (min, max) = control_range(view, idx);
    if super::split::is_split(view, idx) && !super::split::expanded(view, idx) {
        return 0.0;
    }
    let default = if super::split::is_split(view, idx) {
        0.5
    } else if super::field_variant::is_numeric(view, idx) {
        0.0
    } else if super::control_kind(view, idx) == Some(super::ControlKind::Slider) {
        ((f64::from(min) + f64::from(max)) * 0.5) as f32
    } else {
        min
    };
    let value = parse_value_f32(view, idx, "value", default);
    if super::control_kind(view, idx) == Some(super::ControlKind::Slider) {
        sanitize_slider_value(view, idx, value, min, max)
    } else {
        value.clamp(min, max)
    }
}

/// `value` as a range input holds it (HTML §4.10.5.1.13): clamped into
/// `min..=max` and, unless `step="any"`, moved to the nearest `min + n * step`
/// that is not past `max`, the larger of two equally near.
fn sanitize_slider_value(view: MountedDom<'_>, idx: u32, value: f32, min: f32, max: f32) -> f32 {
    match control_step(view, idx) {
        Some(step) => acacia_ui_controls::snap_step(value, min, max, step),
        None => value.clamp(min, max),
    }
}

/// The slider's fill fraction in `0.0..=1.0`.
pub(crate) fn slider_fraction(view: MountedDom<'_>, idx: u32) -> f32 {
    let (min, max) = control_range(view, idx);
    acacia_ui_controls::fraction_of_value(min, max, control_value(view, idx))
}

/// Stream a computed slider value into the `value` attribute in canonical form,
/// repainting only when the byte-identical text actually changes. The single
/// write path shared by the pointer and keyboard drivers.
///
/// Reports the value it wrote, and `None` when the slider already held it, so a
/// caller publishes one change action per actual change rather than one per
/// frame the pointer is held still.
fn write_control_value(state: &mut MountedUiInstance, idx: u32, value: f32) -> Option<f32> {
    let formatted = acacia_ui_controls::format_canonical(value);
    let is_numeric = super::field_variant::is_numeric(state.view(), idx);
    let mut live = state.live_node_mut(idx)?;
    let mut changed = live.set_value("value", &formatted);
    if is_numeric {
        let text_changed = live.write_text(&formatted).unwrap_or(false);
        if text_changed {
            let field = live.text_field_mut();
            field.seat_after(&formatted);
            field.seal();
        }
        changed |= text_changed;
    }
    if !changed {
        return None;
    }
    live.mark_dirty(DirtyFlags::PAINT_DIRTY);
    Some(value)
}

/// A range input's allowed value step (HTML §4.10.5.1.13): `step` when it
/// names a positive number, none for `step="any"`, and 1 otherwise.
fn control_step(view: MountedDom<'_>, idx: u32) -> Option<f32> {
    acacia_ui_controls::parse_step(view.value(idx, "step"), Some(1.0))
}

/// Map a pointer x (canvas space) onto the span the thumb's centre travels and
/// write the resulting value back to the `value` attribute, on the slider's
/// step. Pointer positions past either end clamp to `min`/`max`, which is what
/// gives click-on-track and drag-past-the-edge their expected behaviour.
pub fn set_slider_value_from_pointer(state: &mut MountedUiInstance, idx: u32, pointer_x: f32) -> Option<f32> {
    let rect = absolute_layout_rect(state, idx)?;
    let node = state.view().live_node(idx)?.state().taffy_node?;
    let content = crate::systems::coordinates::content_rect(&state.layout_tree, node, rect);
    let view = state.view();
    let track = super::parts::slider_track_rect(view, idx, &content);
    let knob = super::parts::slider_thumb_size(view, idx, &content).map_or(0.0, |(width, _)| width);
    let (start, length) = super::parts::slider_travel(view, idx, &track, knob);
    let mapped_x = if view.style(idx).direction == acacia_ui_style::Direction::Rtl {
        2.0 * start + length - pointer_x
    } else {
        pointer_x
    };
    let (min, max) = control_range(view, idx);
    let step = control_step(view, idx);
    let value = acacia_ui_controls::value_from_pointer(mapped_x, start, length, 0.0, min, max, step);
    write_control_value(state, idx, value)
}

/// Set a slider's value directly, clamped into its range and, for a range
/// input, onto its step, through the same write a pointer drag and a keyboard
/// step end in. Reports the value it wrote,
/// and `None` when the slider already held it.
pub fn set_control_value(state: &mut MountedUiInstance, idx: u32, value: f32) -> Option<f32> {
    if !value.is_finite() {
        return None;
    }
    if super::split::is_split(state.view(), idx) {
        return super::split::set_value(state, idx, value);
    }
    let view = state.view();
    let (min, max) = control_range(view, idx);
    let value = if super::control_kind(view, idx) == Some(super::ControlKind::Slider) {
        sanitize_slider_value(view, idx, value, min, max)
    } else {
        value.clamp(min, max)
    };
    write_control_value(state, idx, value)
}

/// Nudge a focused slider's value by a keyboard step and write the clamped
/// result back through the same streaming path as the pointer driver.
pub fn step_slider_value(state: &mut MountedUiInstance, idx: u32, op: acacia_ui_controls::StepOp) -> Option<f32> {
    let view = state.view();
    let (min, max) = control_range(view, idx);
    let step = control_step(view, idx);
    let stepped = acacia_ui_controls::step_value(control_value(view, idx), min, max, step, op);
    write_control_value(state, idx, stepped)
}
