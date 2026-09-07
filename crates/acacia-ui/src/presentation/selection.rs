//! What a mounted element has selected.
//!
//! An element says how many records it may have selected with `selection-mode`,
//! and that answer decides which selection facets it offers: `single` offers a
//! selected index and a selected key, `multiple` offers a set of selected keys,
//! and an element that names no mode offers none of them. The rule is closed in
//! both directions, so reading a facet the element does not offer is refused
//! just as firmly as writing one, and a caller never has to guess whether an
//! empty answer means "nothing selected" or "not a selectable element".
//!
//! Within `single` the two spellings are one fact: writing the index clears the
//! key and writing the key clears the index, because until an element is given
//! records there is nothing to translate one into the other with.

use acacia_ui_api::{UiCommandError, UiElementId, UiSelectionMode, SELECTION_MODE_ATTRIBUTE};

use super::element_of;
use crate::mounted::{MountedSelection, UiSelectionKey};
use crate::MountedUiInstance;

/// How many records the element at `node` may have selected.
fn selection_mode(state: &MountedUiInstance, node: u32) -> UiSelectionMode {
    UiSelectionMode::for_element(
        &state.view().node(node).tag,
        state.value_at(node, SELECTION_MODE_ATTRIBUTE),
        state.value_at(node, "multiple"),
    )
}

/// The node `element` names, when it selects in `mode`.
fn element_selecting(
    state: &MountedUiInstance,
    element: UiElementId,
    mode: UiSelectionMode,
    refusal: UiCommandError,
) -> Result<u32, UiCommandError> {
    let node = element_of(state, element)?;
    if selection_mode(state, node) != mode {
        return Err(refusal);
    }
    Ok(node)
}

/// The position of the record a single-selection element has selected.
pub fn presentation_selected_index(
    state: &MountedUiInstance,
    element: UiElementId,
) -> Result<Option<i64>, UiCommandError> {
    let node = element_selecting(
        state,
        element,
        UiSelectionMode::Single,
        UiCommandError::WrongValueKind,
    )?;
    Ok(state.selection_at(node).index)
}

/// Select the record at `index`, or nothing, reporting whether it changed.
pub fn set_presentation_selected_index(
    state: &mut MountedUiInstance,
    element: UiElementId,
    index: Option<i64>,
) -> Result<bool, UiCommandError> {
    let node = element_selecting(
        state,
        element,
        UiSelectionMode::Single,
        UiCommandError::PropertyNotWritable,
    )?;
    // A position before the first record is no position at all; nothing is
    // selected by saying so.
    if index.is_some_and(|index| index < 0) {
        return Err(UiCommandError::WrongValueKind);
    }
    let selection = MountedSelection {
        index,
        keys: Vec::new(),
    };
    let selection = if crate::systems::controls::select::is_select(state.view(), node) {
        crate::systems::controls::select::normalize(state.view(), node, selection)?
    } else {
        selection
    };
    crate::systems::controls::panels::validate_selection(state.view(), node, &selection)?;
    Ok(state.set_selection_at(node, selection))
}

/// The key of the record a single-selection element has selected.
pub fn presentation_selected_key(
    state: &MountedUiInstance,
    element: UiElementId,
) -> Result<Option<UiSelectionKey>, UiCommandError> {
    let node = element_selecting(
        state,
        element,
        UiSelectionMode::Single,
        UiCommandError::WrongValueKind,
    )?;
    Ok(state.selection_at(node).keys.first().cloned())
}

/// Select the record `key` names, or nothing, reporting whether it changed.
pub fn set_presentation_selected_key(
    state: &mut MountedUiInstance,
    element: UiElementId,
    key: Option<UiSelectionKey>,
) -> Result<bool, UiCommandError> {
    let node = element_selecting(
        state,
        element,
        UiSelectionMode::Single,
        UiCommandError::PropertyNotWritable,
    )?;
    let selection = MountedSelection {
        index: None,
        keys: key.into_iter().collect(),
    };
    let selection = if crate::systems::controls::select::is_select(state.view(), node) {
        crate::systems::controls::select::normalize(state.view(), node, selection)?
    } else {
        selection
    };
    crate::systems::controls::panels::validate_selection(state.view(), node, &selection)?;
    Ok(state.set_selection_at(node, selection))
}

/// The keys of the records a multiple-selection element has selected, in the
/// order they were written.
pub fn presentation_selected_keys(
    state: &MountedUiInstance,
    element: UiElementId,
) -> Result<Vec<UiSelectionKey>, UiCommandError> {
    let node = element_selecting(
        state,
        element,
        UiSelectionMode::Multiple,
        UiCommandError::WrongValueKind,
    )?;
    Ok(state.selection_at(node).keys.clone())
}

/// Select exactly the records `keys` names, reporting whether it changed.
pub fn set_presentation_selected_keys(
    state: &mut MountedUiInstance,
    element: UiElementId,
    keys: &[UiSelectionKey],
) -> Result<bool, UiCommandError> {
    let node = element_selecting(
        state,
        element,
        UiSelectionMode::Multiple,
        UiCommandError::PropertyNotWritable,
    )?;
    // The same key twice says one record is selected twice, which is not a
    // selection anything can hold.
    if keys
        .iter()
        .enumerate()
        .any(|(position, key)| keys[position + 1..].contains(key))
    {
        return Err(UiCommandError::WrongValueKind);
    }
    let selection = MountedSelection {
        index: None,
        keys: keys.to_vec(),
    };
    let selection = if crate::systems::controls::select::is_select(state.view(), node) {
        crate::systems::controls::select::normalize(state.view(), node, selection)?
    } else {
        selection
    };
    Ok(state.set_selection_at(node, selection))
}
