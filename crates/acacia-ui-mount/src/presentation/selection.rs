//! What a mounted element has selected.
//!
//! A collection element says how many records it may have selected with
//! `aria-multiselectable` (`"false"` offers a selected index and a selected key,
//! `"true"` offers a set of selected keys, and an element that names none offers
//! none of them), while `select` uses `multiple`. The rule is closed in
//! both directions, so reading a facet the element does not offer is refused
//! just as firmly as writing one, and a caller never has to guess whether an
//! empty answer means "nothing selected" or "not a selectable element".
//!
//! Within `single` the two spellings are one fact: writing the index clears the
//! key and writing the key clears the index, because until an element is given
//! records there is nothing to translate one into the other with.

use acacia_ui_api::{SELECTION_MODE_ATTRIBUTE, UICommandError, UIElementId, UISelectionMode};

use super::element_of;
use crate::MountedUIInstance;
use crate::mounted::{MountedSelection, UISelectionKey};

/// How many records the element at `node` may have selected.
fn selection_mode(state: &MountedUIInstance, node: u32) -> UISelectionMode {
    UISelectionMode::for_element(
        &state.view().node(node).tag,
        state.value_at(node, SELECTION_MODE_ATTRIBUTE),
        state.value_at(node, "multiple"),
    )
}

/// The node `element` names, when it selects in `mode`.
fn element_selecting(
    state: &MountedUIInstance,
    element: UIElementId,
    mode: UISelectionMode,
    refusal: UICommandError,
) -> Result<u32, UICommandError> {
    let node = element_of(state, element)?;
    if selection_mode(state, node) != mode {
        return Err(refusal);
    }
    Ok(node)
}

/// The position of the record a single-selection element has selected.
pub fn presentation_selected_index(
    state: &MountedUIInstance,
    element: UIElementId,
) -> Result<Option<i64>, UICommandError> {
    let node = element_selecting(state, element, UISelectionMode::Single, UICommandError::WrongValueKind)?;
    Ok(state.selection_at(node).index)
}

/// Select the record at `index`, or nothing, reporting whether it changed.
pub fn set_presentation_selected_index(
    state: &mut MountedUIInstance,
    element: UIElementId,
    index: Option<i64>,
) -> Result<bool, UICommandError> {
    let node = element_selecting(
        state,
        element,
        UISelectionMode::Single,
        UICommandError::PropertyNotWritable,
    )?;
    // A position before the first record is no position at all; nothing is
    // selected by saying so.
    if index.is_some_and(|index| index < 0) {
        return Err(UICommandError::WrongValueKind);
    }
    let selection = MountedSelection {
        index,
        keys: Vec::new(),
    };
    let selection = state.normalized_selection(node, selection)?;
    let mut live = state.live_node_mut(node).ok_or(crate::UIHandleRefusal::Stale)?;
    Ok(live.set_selection(selection))
}

/// The key of the record a single-selection element has selected.
pub fn presentation_selected_key(
    state: &MountedUIInstance,
    element: UIElementId,
) -> Result<Option<UISelectionKey>, UICommandError> {
    let node = element_selecting(state, element, UISelectionMode::Single, UICommandError::WrongValueKind)?;
    Ok(state.selection_at(node).keys.first().cloned())
}

/// Select the record `key` names, or nothing, reporting whether it changed.
pub fn set_presentation_selected_key(
    state: &mut MountedUIInstance,
    element: UIElementId,
    key: Option<UISelectionKey>,
) -> Result<bool, UICommandError> {
    let node = element_selecting(
        state,
        element,
        UISelectionMode::Single,
        UICommandError::PropertyNotWritable,
    )?;
    let selection = MountedSelection {
        index: None,
        keys: key.into_iter().collect(),
    };
    let selection = state.normalized_selection(node, selection)?;
    let mut live = state.live_node_mut(node).ok_or(crate::UIHandleRefusal::Stale)?;
    Ok(live.set_selection(selection))
}

/// The keys of the records a multiple-selection element has selected, in the
/// order they were written.
pub fn presentation_selected_keys(
    state: &MountedUIInstance,
    element: UIElementId,
) -> Result<Vec<UISelectionKey>, UICommandError> {
    let node = element_selecting(
        state,
        element,
        UISelectionMode::Multiple,
        UICommandError::WrongValueKind,
    )?;
    Ok(state.selection_at(node).keys.clone())
}

/// Select exactly the records `keys` names, reporting whether it changed.
pub fn set_presentation_selected_keys(
    state: &mut MountedUIInstance,
    element: UIElementId,
    keys: &[UISelectionKey],
) -> Result<bool, UICommandError> {
    let node = element_selecting(
        state,
        element,
        UISelectionMode::Multiple,
        UICommandError::PropertyNotWritable,
    )?;
    // The same key twice says one record is selected twice, which is not a
    // selection anything can hold.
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
    let selection = state.normalized_selection(node, selection)?;
    let mut live = state.live_node_mut(node).ok_or(crate::UIHandleRefusal::Stale)?;
    Ok(live.set_selection(selection))
}
