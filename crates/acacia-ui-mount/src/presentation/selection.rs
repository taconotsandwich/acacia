//! What a mounted element has selected.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{SELECTION_MODE_ATTRIBUTE, UICommandError, UIElementId, UISelectionMode};

use super::element_of;
use crate::MountedUIInstance;
use crate::ecs_dom::UIWorldViews;
use crate::mounted::{MountedSelection, UISelectionKey};

fn selection_mode(world: &World, state: &MountedUIInstance, node: Entity) -> UISelectionMode {
    let views = UIWorldViews::new(world);
    let tree = views.tree(state);
    UISelectionMode::for_element(
        tree.tag(node),
        tree.value(node, SELECTION_MODE_ATTRIBUTE),
        tree.value(node, "multiple"),
    )
}

fn element_selecting(
    world: &World,
    state: &MountedUIInstance,
    element: UIElementId,
    mode: UISelectionMode,
    refusal: UICommandError,
) -> Result<Entity, UICommandError> {
    let node = element_of(world, state, element)?;
    if selection_mode(world, state, node) != mode {
        return Err(refusal);
    }
    Ok(node)
}

pub fn presentation_selected_index(
    world: &World,
    state: &MountedUIInstance,
    element: UIElementId,
) -> Result<Option<i64>, UICommandError> {
    let node = element_selecting(
        world,
        state,
        element,
        UISelectionMode::Single,
        UICommandError::WrongValueKind,
    )?;
    Ok(state.selection_at(world, node).index)
}

pub fn set_presentation_selected_index(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: UIElementId,
    index: Option<i64>,
) -> Result<bool, UICommandError> {
    let node = element_selecting(
        world,
        state,
        element,
        UISelectionMode::Single,
        UICommandError::PropertyNotWritable,
    )?;
    if index.is_some_and(|index| index < 0) {
        return Err(UICommandError::WrongValueKind);
    }
    let selection = MountedSelection {
        index,
        keys: Vec::new(),
    };
    let selection = state.normalized_selection(world, node, selection)?;
    Ok(state.set_selection_slot(world, node, selection))
}

pub fn presentation_selected_key(
    world: &World,
    state: &MountedUIInstance,
    element: UIElementId,
) -> Result<Option<UISelectionKey>, UICommandError> {
    let node = element_selecting(
        world,
        state,
        element,
        UISelectionMode::Single,
        UICommandError::WrongValueKind,
    )?;
    Ok(state.selection_at(world, node).keys.first().cloned())
}

pub fn set_presentation_selected_key(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: UIElementId,
    key: Option<UISelectionKey>,
) -> Result<bool, UICommandError> {
    let node = element_selecting(
        world,
        state,
        element,
        UISelectionMode::Single,
        UICommandError::PropertyNotWritable,
    )?;
    let selection = MountedSelection {
        index: None,
        keys: key.into_iter().collect(),
    };
    let selection = state.normalized_selection(world, node, selection)?;
    Ok(state.set_selection_slot(world, node, selection))
}

pub fn presentation_selected_keys(
    world: &World,
    state: &MountedUIInstance,
    element: UIElementId,
) -> Result<Vec<UISelectionKey>, UICommandError> {
    let node = element_selecting(
        world,
        state,
        element,
        UISelectionMode::Multiple,
        UICommandError::WrongValueKind,
    )?;
    Ok(state.selection_at(world, node).keys)
}

pub fn set_presentation_selected_keys(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: UIElementId,
    keys: &[UISelectionKey],
) -> Result<bool, UICommandError> {
    let node = element_selecting(
        world,
        state,
        element,
        UISelectionMode::Multiple,
        UICommandError::PropertyNotWritable,
    )?;
    if keys
        .iter()
        .enumerate()
        .any(|(position, key)| keys[position + 1..].contains(key))
    {
        return Err(UICommandError::WrongValueKind);
    }
    let selection = MountedSelection {
        index: None,
        keys: keys.to_vec(),
    };
    let selection = state.normalized_selection(world, node, selection)?;
    Ok(state.set_selection_slot(world, node, selection))
}
