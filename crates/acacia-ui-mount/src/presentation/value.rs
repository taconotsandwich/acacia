//! The typed value facets of a mounted element.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UICommandError, UIElementId};
use acacia_ui_layout::DirtyFlags;

use super::element_of;
use crate::MountedUIInstance;
use crate::components::UIElement;
use crate::ecs_dom::UIWorldViews;
use crate::systems::controls::{ControlKind, control_kind, control_value, progress, set_checked, set_control_value};

fn numeric_of(
    world: &World,
    state: &MountedUIInstance,
    element: UIElementId,
    refusal: UICommandError,
) -> Result<Entity, UICommandError> {
    let node = element_of(world, state, element)?;
    let views = UIWorldViews::new(world);
    let tree = views.tree(state);
    if !matches!(
        control_kind(tree, node),
        Some(ControlKind::Slider | ControlKind::SplitView)
    ) && !progress::is_progress(tree, node)
        && !crate::systems::controls::field_variant::is_numeric(tree, node)
    {
        return Err(refusal);
    }
    Ok(node)
}

fn two_state_of(
    world: &World,
    state: &MountedUIInstance,
    element: UIElementId,
    refusal: UICommandError,
) -> Result<Entity, UICommandError> {
    let node = element_of(world, state, element)?;
    let views = UIWorldViews::new(world);
    if !control_kind(views.tree(state), node).is_some_and(ControlKind::is_two_state) {
        return Err(refusal);
    }
    Ok(node)
}

fn element_node(
    world: &World,
    state: &MountedUIInstance,
    element: UIElementId,
    refusal: UICommandError,
) -> Result<Entity, UICommandError> {
    let node = element_of(world, state, element)?;
    if world.get::<UIElement>(node).is_none() {
        return Err(refusal);
    }
    Ok(node)
}

pub fn presentation_number(
    world: &World,
    state: &MountedUIInstance,
    element: UIElementId,
) -> Result<f64, UICommandError> {
    let node = numeric_of(world, state, element, UICommandError::WrongValueKind)?;
    let views = UIWorldViews::new(world);
    Ok(f64::from(control_value(views.tree(state), node)))
}

pub fn set_presentation_number(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: UIElementId,
    value: f64,
) -> Result<bool, UICommandError> {
    let node = numeric_of(world, state, element, UICommandError::PropertyNotWritable)?;
    if !value.is_finite() {
        return Err(UICommandError::WrongValueKind);
    }
    let value = value.clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32;
    let changed = set_control_value(world, state, node, value).is_some();
    crate::systems::controls::field_edit::sync_committed_baseline(world, state, node);
    Ok(changed)
}

pub fn presentation_checked(
    world: &World,
    state: &MountedUIInstance,
    element: UIElementId,
) -> Result<bool, UICommandError> {
    let node = two_state_of(world, state, element, UICommandError::WrongValueKind)?;
    Ok(state.is_checked(world, node))
}

pub fn set_presentation_checked(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: UIElementId,
    checked: bool,
) -> Result<bool, UICommandError> {
    let node = two_state_of(world, state, element, UICommandError::PropertyNotWritable)?;
    Ok(set_checked(world, state, node, checked))
}

pub fn presentation_enabled(
    world: &World,
    state: &MountedUIInstance,
    element: UIElementId,
) -> Result<bool, UICommandError> {
    let node = element_node(world, state, element, UICommandError::WrongValueKind)?;
    Ok(!state.is_disabled(world, node))
}

pub fn set_presentation_enabled(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: UIElementId,
    enabled: bool,
) -> Result<bool, UICommandError> {
    let node = element_node(world, state, element, UICommandError::PropertyNotWritable)?;
    Ok(set_enabled_at(world, state, node, enabled))
}

pub(crate) fn set_enabled_at(world: &mut World, state: &mut MountedUIInstance, node: Entity, enabled: bool) -> bool {
    if state.is_disabled(world, node) != enabled {
        return false;
    }
    if world.get::<UIElement>(node).is_none() {
        return false;
    }
    state.set_value_slot(world, node, "disabled", if enabled { "false" } else { "true" });
    state.mark_dirty_slot(world, node, DirtyFlags::STYLE_DIRTY | DirtyFlags::PAINT_DIRTY);
    true
}

pub fn presentation_hidden(
    world: &World,
    state: &MountedUIInstance,
    element: UIElementId,
) -> Result<bool, UICommandError> {
    let node = element_node(world, state, element, UICommandError::WrongValueKind)?;
    Ok(state.is_hidden_at(world, node))
}

pub fn set_presentation_hidden(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: UIElementId,
    hidden: bool,
) -> Result<bool, UICommandError> {
    let node = element_node(world, state, element, UICommandError::PropertyNotWritable)?;
    Ok(state.set_hidden_slot(world, node, hidden))
}
