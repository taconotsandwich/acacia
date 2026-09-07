use crate::{MountedUiInstance, UiSelectionKey};
use acacia_ui_api::{UiCommandError, UiElementId};

fn target(
    state: &MountedUiInstance,
    element: UiElementId,
    key: &UiSelectionKey,
) -> Result<usize, UiCommandError> {
    let node = super::element_of(state, element)?;
    let view = state
        .tree_view_index(node)
        .ok_or(UiCommandError::WrongValueKind)?;
    let collection = state.document.collection_views[view].collection;
    if !state
        .collection_records(collection)
        .unwrap_or_default()
        .iter()
        .any(|record| &record.key == key)
    {
        return Err(UiCommandError::UnknownElement);
    }
    Ok(view)
}

/// Whether a tree projects the children of a record, including offscreen records.
pub fn presentation_tree_expanded(
    state: &MountedUiInstance,
    element: UiElementId,
    key: &UiSelectionKey,
) -> Result<bool, UiCommandError> {
    let view = target(state, element, key)?;
    Ok(state
        .collections
        .projection(view)
        .is_some_and(|projection| projection.expanded.contains(key)))
}

/// Expand or collapse one full typed record key in this tree view.
pub fn set_presentation_tree_expanded(
    state: &mut MountedUiInstance,
    element: UiElementId,
    key: &UiSelectionKey,
    expanded: bool,
) -> Result<bool, UiCommandError> {
    let view = target(state, element, key)?;
    let collection = state.document.collection_views[view].collection;
    if expanded
        && !state
            .collection_records(collection)
            .unwrap_or_default()
            .iter()
            .any(|record| record.parent.as_ref() == Some(key))
    {
        return Err(UiCommandError::WrongValueKind);
    }
    let projection = state
        .collections
        .projection_mut(view)
        .ok_or(UiCommandError::UnknownElement)?;
    if projection.expanded.contains(key) == expanded {
        return Ok(false);
    }
    if expanded {
        projection.expanded.push(key.clone());
    } else {
        projection.expanded.retain(|known| known != key);
    }
    state.project_collection(collection);
    Ok(true)
}
