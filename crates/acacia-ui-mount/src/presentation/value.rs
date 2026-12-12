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
use crate::MountedUiInstance;
use crate::systems::controls::{ControlKind, control_kind, control_value, progress, set_checked, set_control_value};

/// Resolve an element that offers a numeric value.
fn numeric_of(state: &MountedUiInstance, element: UiElementId, refusal: UiCommandError) -> Result<u32, UiCommandError> {
    let node = element_of(state, element)?;
    if !matches!(
        control_kind(state.view(), node),
        Some(ControlKind::Slider | ControlKind::SplitView)
    ) && !progress::is_progress(state.view(), node)
        && !crate::systems::controls::field_variant::is_numeric(state.view(), node)
    {
        return Err(refusal);
    }
    Ok(node)
}

/// The node `element` names, when it is a control that is on or off.
///
/// A toggle and a radio hold the same thing and differ in what turning one on
/// does to its neighbours, so both answer the checked facet.
fn two_state_of(
    state: &MountedUiInstance,
    element: UiElementId,
    refusal: UiCommandError,
) -> Result<u32, UiCommandError> {
    let node = element_of(state, element)?;
    if !control_kind(state.view(), node).is_some_and(ControlKind::is_two_state) {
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

/// A numeric control's value, clamped into its authored range.
pub fn presentation_number(state: &MountedUiInstance, element: UiElementId) -> Result<f64, UiCommandError> {
    let node = numeric_of(state, element, UiCommandError::WrongValueKind)?;
    Ok(f64::from(control_value(state.view(), node)))
}

/// Set a numeric control's value, clamped into its range, reporting whether it changed.
///
/// The write ends in the same canonical formatting a pointer drag and a
/// keyboard step end in, so a value set from a script and one dragged to the
/// same place are the same value.
pub fn set_presentation_number(
    state: &mut MountedUiInstance,
    element: UiElementId,
    value: f64,
) -> Result<bool, UiCommandError> {
    let node = numeric_of(state, element, UiCommandError::PropertyNotWritable)?;
    if !value.is_finite() {
        return Err(UiCommandError::WrongValueKind);
    }
    let value = value.clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32;
    let changed = set_control_value(state, node, value).is_some();
    crate::systems::controls::field_edit::sync_committed_baseline(state, node);
    Ok(changed)
}

/// Whether a two-state control is checked.
pub fn presentation_checked(state: &MountedUiInstance, element: UiElementId) -> Result<bool, UiCommandError> {
    let node = two_state_of(state, element, UiCommandError::WrongValueKind)?;
    Ok(state.is_checked(node))
}

/// Check or uncheck a two-state control, reporting whether it changed.
///
/// Checking a radio takes its group from whichever member held it, through the
/// same write a press ends in: a group has one answer however it was set.
pub fn set_presentation_checked(
    state: &mut MountedUiInstance,
    element: UiElementId,
    checked: bool,
) -> Result<bool, UiCommandError> {
    let node = two_state_of(state, element, UiCommandError::PropertyNotWritable)?;
    Ok(set_checked(state, node, checked))
}

/// Whether an element responds to input. An element the author wrote
/// `disabled` on starts disabled; nothing else seeds it.
pub fn presentation_enabled(state: &MountedUiInstance, element: UiElementId) -> Result<bool, UiCommandError> {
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
    if state.is_disabled(node) != enabled {
        return false;
    }
    let Some(mut live) = state.live_node_mut(node) else {
        return false;
    };
    live.set_value("disabled", if enabled { "false" } else { "true" });
    live.mark_dirty(DirtyFlags::STYLE_DIRTY | DirtyFlags::PAINT_DIRTY);
    true
}

/// Whether the runtime gate on an element is open.
///
/// This answers the gate, not what the element resolves to: an element the
/// author hid with `display: none` or `visibility: hidden` reports the gate it
/// was given, so a write and the read after it agree.
pub fn presentation_visible(state: &MountedUiInstance, element: UiElementId) -> Result<bool, UiCommandError> {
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
    let mut live = state.live_node_mut(node).ok_or(crate::UiHandleRefusal::Stale)?;
    Ok(live.set_visible(visible))
}
