use acacia_ecs::World;
use acacia_ui_api::{UICommandError, UIElementId};

use crate::{MountedUIInstance, UISelectionKey};

fn target(
    world: &World,
    state: &MountedUIInstance,
    element: UIElementId,
    key: &UISelectionKey,
) -> Result<usize, UICommandError> {
    let node = super::element_of(world, state, element)?;
    let view = state
        .tree_view_index(world, node)
        .ok_or(UICommandError::WrongValueKind)?;
    let collection = state.collection_views[view].collection;
    if !state
        .collection_records(collection)
        .unwrap_or_default()
        .iter()
        .any(|record| &record.key == key)
    {
        return Err(UICommandError::UnknownElement);
    }
    Ok(view)
}

pub fn presentation_tree_expanded(
    world: &World,
    state: &MountedUIInstance,
    element: UIElementId,
    key: &UISelectionKey,
) -> Result<bool, UICommandError> {
    let view = target(world, state, element, key)?;
    Ok(state
        .collections
        .projection(view)
        .is_some_and(|projection| projection.expanded.contains(key)))
}

pub fn set_presentation_tree_expanded(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: UIElementId,
    key: &UISelectionKey,
    expanded: bool,
) -> Result<bool, UICommandError> {
    let view = target(world, state, element, key)?;
    let collection = state.collection_views[view].collection;
    if expanded
        && !state
            .collection_records(collection)
            .unwrap_or_default()
            .iter()
            .any(|record| record.parent.as_ref() == Some(key))
    {
        return Err(UICommandError::WrongValueKind);
    }
    let projection = state
        .collections
        .projection_mut(view)
        .ok_or(UICommandError::UnknownElement)?;
    if projection.expanded.contains(key) == expanded {
        return Ok(false);
    }
    if expanded {
        projection.expanded.push(key.clone());
    } else {
        projection.expanded.retain(|known| known != key);
    }
    state.project_collection(world, collection);
    Ok(true)
}
