//! An input's value as a number (HTML `valueAsNumber`).
//!
//! It is offered by the inputs HTML gives it to: a number field and a range
//! control hold a number already, and a date-like input reads its value as
//! the number its type converts it to. A value that is empty or reads as no
//! number has no number, where HTML reads NaN, and writing no number empties
//! the value, which a range control then holds as its default. A number that
//! is not finite is refused, as HTML throws on one.

use acacia_ui_api::{UiCommandError, UiElementId};

use super::element_of;
use crate::mounted::{MountedDom, MountedUIInstance};
use crate::systems::controls::date_time::DateKind;
use crate::systems::controls::{
    ControlKind, control_kind, control_range, control_value, field_edit, field_variant, picker, set_control_value,
};

/// Whether the control at `node` has a value as a number.
pub(crate) fn offers_value_as_number(view: MountedDom<'_>, node: u32) -> bool {
    DateKind::of(view, node).is_some()
        || field_variant::is_numeric(view, node)
        || control_kind(view, node) == Some(ControlKind::Slider)
}

/// The value of the control at `node` as a number, if it holds one.
fn value_as_number_at(view: MountedDom<'_>, node: u32) -> Option<f64> {
    if let Some(kind) = DateKind::of(view, node) {
        return kind.parse(picker::value(view, node));
    }
    if field_variant::is_numeric(view, node) {
        return view
            .direct_text_content(node)
            .and_then(|text| text.trim().parse::<f64>().ok())
            .filter(|number| number.is_finite());
    }
    Some(f64::from(control_value(view, node)))
}

/// Write `number` as the value of the control at `node`, or empty it with
/// `None`, reporting whether it changed. The caller has refused a number
/// that is not finite.
pub(crate) fn set_value_as_number_at(state: &mut MountedUIInstance, node: u32, number: Option<f64>) -> bool {
    let view = state.view();
    if let Some(kind) = DateKind::of(view, node) {
        let text = number.and_then(|number| kind.format(number)).unwrap_or_default();
        return picker::set_value(state, node, &text);
    }
    let (min, max) = control_range(view, node);
    let number = match number {
        Some(number) => number,
        None if field_variant::is_numeric(view, node) => {
            let changed = state
                .live_node_mut(node)
                .and_then(|mut live| live.write_text("").ok())
                .unwrap_or(false);
            field_edit::sync_committed_baseline(state, node);
            return changed;
        }
        None => (f64::from(min) + f64::from(max)) * 0.5,
    };
    let number = number.clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32;
    let changed = set_control_value(state, node, number).is_some();
    field_edit::sync_committed_baseline(state, node);
    changed
}

/// The value of the input `element` names as a number, or `None` while it
/// holds none.
pub fn presentation_value_as_number(
    state: &MountedUIInstance,
    element: UiElementId,
) -> Result<Option<f64>, UiCommandError> {
    let node = element_of(state, element)?;
    if !offers_value_as_number(state.view(), node) {
        return Err(UiCommandError::WrongValueKind);
    }
    Ok(value_as_number_at(state.view(), node))
}

/// Write `number` as the value of the input `element` names, or empty it
/// with `None`, reporting whether it changed.
pub fn set_presentation_value_as_number(
    state: &mut MountedUIInstance,
    element: UiElementId,
    number: Option<f64>,
) -> Result<bool, UiCommandError> {
    let node = element_of(state, element)?;
    if !offers_value_as_number(state.view(), node) {
        return Err(UiCommandError::PropertyNotWritable);
    }
    if number.is_some_and(|number| !number.is_finite()) {
        return Err(UiCommandError::WrongValueKind);
    }
    Ok(set_value_as_number_at(state, node, number))
}
