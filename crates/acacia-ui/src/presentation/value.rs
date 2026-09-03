//! The typed value facets of a mounted element.
//!
//! A facet is something an element has or has not: a slider has a number, a
//! two-state control has a checked state, every element is enabled or not and
//! shown or not. Reading a facet an element does not offer is refused as the
//! wrong kind of value and writing one as a property that is not writable, so a
//! caller is told which of the two it got wrong instead of being handed a
//! default that means nothing.

use acacia_ui_api::{UiCommandError, UiElementId};
use acacia_ui_layout::DirtyFlags;

use super::element_of;
use crate::systems::controls::{
    control_kind, set_checked, set_slider_value, slider_value, ControlKind,
};
use crate::MountedUiInstance;

/// The node `element` names, when it is a control of `kind`.
fn control_of(
    state: &MountedUiInstance,
    element: UiElementId,
    kind: ControlKind,
    refusal: UiCommandError,
) -> Result<u32, UiCommandError> {
    let node = element_of(state, element)?;
    if control_kind(state.view(), node) != Some(kind) {
        return Err(refusal);
    }
    Ok(node)
}

/// The node `element` names, when it is an element rather than a text run.
///
/// Enabled and visible are facets of an element: a text run is what an element
/// says, and is shown or disabled with the element that holds it.
fn element_node(
    state: &MountedUiInstance,
    element: UiElementId,
    refusal: UiCommandError,
) -> Result<u32, UiCommandError> {
    let node = element_of(state, element)?;
    if !state.dom().nodes[node as usize].is_element() {
        return Err(refusal);
    }
    Ok(node)
}

/// A slider's value, clamped into the range it was authored with.
pub fn presentation_number(
    state: &MountedUiInstance,
    element: UiElementId,
) -> Result<f64, UiCommandError> {
    let node = control_of(
        state,
        element,
        ControlKind::Slider,
        UiCommandError::WrongValueKind,
    )?;
    Ok(f64::from(slider_value(state.view(), node)))
}

/// Set a slider's value, clamped into its range, reporting whether it changed.
///
/// The write ends in the same canonical formatting a pointer drag and a
/// keyboard step end in, so a value set from a script and one dragged to the
/// same place are the same value.
pub fn set_presentation_number(
    state: &mut MountedUiInstance,
    element: UiElementId,
    value: f64,
) -> Result<bool, UiCommandError> {
    let node = control_of(
        state,
        element,
        ControlKind::Slider,
        UiCommandError::PropertyNotWritable,
    )?;
    if !value.is_finite() {
        return Err(UiCommandError::WrongValueKind);
    }
    Ok(set_slider_value(state, node, value as f32).is_some())
}

/// Whether a two-state control is checked.
pub fn presentation_checked(
    state: &MountedUiInstance,
    element: UiElementId,
) -> Result<bool, UiCommandError> {
    let node = control_of(
        state,
        element,
        ControlKind::Toggle,
        UiCommandError::WrongValueKind,
    )?;
    Ok(state.is_checked(node))
}

/// Check or uncheck a two-state control, reporting whether it changed.
pub fn set_presentation_checked(
    state: &mut MountedUiInstance,
    element: UiElementId,
    checked: bool,
) -> Result<bool, UiCommandError> {
    let node = control_of(
        state,
        element,
        ControlKind::Toggle,
        UiCommandError::PropertyNotWritable,
    )?;
    Ok(set_checked(state, node, checked))
}

/// Whether an element responds to input. An element the author wrote
/// `disabled` on starts disabled; nothing else seeds it.
pub fn presentation_enabled(
    state: &MountedUiInstance,
    element: UiElementId,
) -> Result<bool, UiCommandError> {
    let node = element_node(state, element, UiCommandError::WrongValueKind)?;
    Ok(!state.is_disabled(node))
}

/// Enable or disable an element, reporting whether it changed.
///
/// A disabled control does not respond to input and neither do the elements
/// inside it, and `:disabled` decides which rules match it, so the change
/// restyles and repaints.
pub fn set_presentation_enabled(
    state: &mut MountedUiInstance,
    element: UiElementId,
    enabled: bool,
) -> Result<bool, UiCommandError> {
    let node = element_node(state, element, UiCommandError::PropertyNotWritable)?;
    Ok(set_enabled_at(state, node, enabled))
}

/// Enable or disable the node at `node`, reporting whether it changed.
///
/// The identity a caller names has already been resolved here, so a binding
/// driving the same facet writes it the one way this surface does rather than
/// restating what disabling an element means.
pub(crate) fn set_enabled_at(state: &mut MountedUiInstance, node: u32, enabled: bool) -> bool {
    if !state.is_disabled(node) == enabled {
        return false;
    }
    state.set_value_at(node, "disabled", if enabled { "false" } else { "true" });
    state.mark_dirty(node, DirtyFlags::STYLE_DIRTY | DirtyFlags::PAINT_DIRTY);
    true
}

/// Whether the runtime gate on an element is open.
///
/// This answers the gate, not what the element resolves to: an element the
/// author hid with `display: none` or `visibility: hidden` reports the gate it
/// was given, so a write and the read after it agree.
pub fn presentation_visible(
    state: &MountedUiInstance,
    element: UiElementId,
) -> Result<bool, UiCommandError> {
    let node = element_node(state, element, UiCommandError::WrongValueKind)?;
    Ok(state.is_visible_at(node))
}

/// Show or hide an element at runtime, reporting whether it changed.
///
/// Hiding takes the element and everything under it out of layout, paint,
/// hit-testing and the semantic tree. Showing removes the runtime gate and
/// nothing else: an element the author hid stays hidden.
pub fn set_presentation_visible(
    state: &mut MountedUiInstance,
    element: UiElementId,
    visible: bool,
) -> Result<bool, UiCommandError> {
    let node = element_node(state, element, UiCommandError::PropertyNotWritable)?;
    Ok(state.set_visible_at(node, visible))
}
