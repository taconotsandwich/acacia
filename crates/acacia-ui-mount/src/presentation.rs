//! The typed presentation surface of one mounted instance.
//!
//! Every entry point here names an element by the identity the instance handed
//! out, reads or writes one facet of it, and answers a refusal from the closed
//! `UiCommandError` set the canonical command manifest fixes. Nothing here
//! touches the document, so a second canvas mounting the same document is
//! unaffected by any of it, and nothing here changes topology: an element the
//! author did not write cannot be reached, created or deleted through this
//! surface.

pub mod binding;
pub mod collection;
mod collection_focus;
pub use collection_focus::try_presentation_collection_focus;
mod draw;
pub use draw::{DRAW_ELEMENT, UiDrawItem, presentation_draw_list, replace_presentation_draw_list};
pub use draw::{DrawList, DrawShapes};
mod focus;
mod geometry;
mod popup;
mod scroll;
mod selection;
mod text_ranges;
mod text_selection;
mod tree;
mod value;

use acacia_ui_api::{UiActionId, UiCommandError, UiElementId, UiPropertyId, UiPropertyValue, UiStateId};

use crate::mounted::UiHandleRefusal;
use crate::{DomTree, MountedUiInstance, UiDocumentStore};

pub use binding::{
    UiBindingValue, UiBindingWrite, apply_presentation_bindings, presentation_binding, set_presentation_binding,
};
pub use collection::{apply_presentation_collection_diff, presentation_collection, replace_presentation_collection};
pub use focus::{FocusPath, focus_paths};
pub use focus::{clear_presentation_focus, move_presentation_focus, presentation_focus_within, try_presentation_focus};
pub use geometry::{presentation_element_rect, presentation_hit_test};
pub use popup::{try_presentation_close_popup, try_presentation_open_modal, try_presentation_open_popup};
pub use scroll::{try_presentation_scroll_into_view, try_presentation_set_scroll_offset};
pub use selection::{
    presentation_selected_index, presentation_selected_key, presentation_selected_keys,
    set_presentation_selected_index, set_presentation_selected_key, set_presentation_selected_keys,
};
pub use text_ranges::set_presentation_text_ranges;
pub use text_selection::{
    presentation_text_selection, set_presentation_text_selection, try_presentation_replace_selection,
};
pub use tree::{presentation_tree_expanded, set_presentation_tree_expanded};
pub use value::{
    presentation_checked, presentation_enabled, presentation_number, presentation_visible, set_presentation_checked,
    set_presentation_enabled, set_presentation_number, set_presentation_visible,
};

impl From<UiHandleRefusal> for UiCommandError {
    /// The mounted layer refuses in its own terms; every caller of this surface
    /// is answered from the one closed set, so a refusal is always something a
    /// script can branch on rather than a message it has to read.
    fn from(refusal: UiHandleRefusal) -> Self {
        match refusal {
            UiHandleRefusal::Stale => Self::StaleGeneration,
            UiHandleRefusal::ForeignInstance => Self::UnknownElement,
            // Replacing the text of an element that holds element children or
            // several authored runs would delete what the author wrote, which
            // is the one thing this surface never does.
            UiHandleRefusal::NotWritableText => Self::TopologyMutation,
            UiHandleRefusal::NotALonghand => Self::PropertyNotWritable,
            UiHandleRefusal::UnsupportedValue => Self::WrongValueKind,
        }
    }
}

/// The canvas whose mount answers for `element`.
/// Slot ranges are unique, and a known slot at another generation is stale.
pub fn element_owner(store: &UiDocumentStore, element: UiElementId) -> Result<acacia_core::Entity, UiCommandError> {
    let mut stale = false;
    for (&canvas, state) in store.iter() {
        match state.resolve(element) {
            Ok(_) => return Ok(canvas),
            Err(UiHandleRefusal::ForeignInstance) => continue,
            Err(_) => stale = true,
        }
    }
    if stale {
        return Err(UiCommandError::StaleGeneration);
    }
    Err(UiCommandError::UnknownElement)
}

/// The node `element` names on this instance, or why it names none.
pub fn element_of(state: &MountedUiInstance, element: UiElementId) -> Result<u32, UiCommandError> {
    state.resolve(element).map_err(Into::into)
}

/// The text of an element's writable text slot.
///
/// An element holds one when the document holds a single run for it, or none
/// at all; one with element children or several runs holds no slot and has no
/// text to answer with.
pub fn presentation_text(state: &MountedUiInstance, element: UiElementId) -> Result<String, UiCommandError> {
    let node = element_of(state, element)?;
    if state.text_slot_of(node).is_none() {
        return Err(UiCommandError::WrongValueKind);
    }
    Ok(state.direct_text_content(node).unwrap_or_default())
}

/// Replace the text of an element's writable text slot.
///
/// Returns whether the mutation changed anything.
pub fn set_presentation_text(
    state: &mut MountedUiInstance,
    element: UiElementId,
    value: &str,
) -> Result<bool, UiCommandError> {
    let node = element_of(state, element)?;
    let mut live = state.live_node_mut(node).ok_or(UiHandleRefusal::Stale)?;
    live.write_text(value).map_err(Into::into)
}

/// Write one canonical longhand onto an element, as if the author had written
/// it inline.
///
/// The property is named by its registry identifier and the value is the
/// canonical typed value, so no CSS is composed here and none is parsed. That
/// longhand's own row says which payload kinds and which keywords it accepts,
/// and anything else is refused at the write instead of being stored and
/// dropped later. `arena` holds the bytes any reference in `value` points
/// into.
///
/// Returns whether the mutation changed anything.
pub fn set_presentation_style(
    state: &mut MountedUiInstance,
    element: UiElementId,
    property: UiPropertyId,
    value: &UiPropertyValue,
    arena: &[u8],
) -> Result<bool, UiCommandError> {
    let node = element_of(state, element)?;
    let mut live = state.live_node_mut(node).ok_or(UiHandleRefusal::Stale)?;
    live.write_style(property, value, arena).map_err(Into::into)
}

/// Clear one canonical longhand's runtime override on an element, handing that
/// longhand back to the cascade. What the author wrote is untouched and wins
/// again, because an override never wrote over it.
///
/// Returns whether the mutation changed anything.
pub fn clear_presentation_style(
    state: &mut MountedUiInstance,
    element: UiElementId,
    property: UiPropertyId,
) -> Result<bool, UiCommandError> {
    let node = element_of(state, element)?;
    let mut live = state.live_node_mut(node).ok_or(UiHandleRefusal::Stale)?;
    live.clear_style(property).map_err(Into::into)
}

/// Write one custom material property override onto an element.
pub fn set_presentation_material_property(
    state: &mut MountedUiInstance,
    element: UiElementId,
    property: &str,
    value: acacia_value::Value,
) -> Result<bool, UiCommandError> {
    let node = element_of(state, element)?;
    let mut live = state.live_node_mut(node).ok_or(UiHandleRefusal::Stale)?;
    live.write_material_property(property, value).map_err(Into::into)
}

/// Clear one custom material property override on an element.
pub fn clear_presentation_material_property(
    state: &mut MountedUiInstance,
    element: UiElementId,
    property: &str,
) -> Result<bool, UiCommandError> {
    let node = element_of(state, element)?;
    let mut live = state.live_node_mut(node).ok_or(UiHandleRefusal::Stale)?;
    live.clear_material_property(property).map_err(Into::into)
}

/// Add or remove one class on an element.
///
/// Returns whether the mutation changed anything.
pub fn set_presentation_class(
    state: &mut MountedUiInstance,
    element: UiElementId,
    class_name: &str,
    enabled: bool,
) -> Result<bool, UiCommandError> {
    let node = element_of(state, element)?;
    let mut live = state.live_node_mut(node).ok_or(UiHandleRefusal::Stale)?;
    Ok(live.write_class(class_name, enabled))
}

/// Set or clear one custom presentation state on an element.
///
/// The name is interned once, so the identifier this writes is the one
/// `:state(name)` carries and the one the presentation `TrySetState` command
/// addresses the same state by. Nothing about the name is stored on the
/// element: what it holds is the identifier.
///
/// Returns whether the mutation changed anything.
pub fn set_presentation_state(
    state: &mut MountedUiInstance,
    element: UiElementId,
    state_name: &str,
    enabled: bool,
) -> Result<bool, UiCommandError> {
    let node = element_of(state, element)?;
    let custom_state: UiStateId = acacia_ui_style::intern_custom_state(state_name);
    let mut live = state.live_node_mut(node).ok_or(UiHandleRefusal::Stale)?;
    Ok(live.write_custom_state(custom_state, enabled))
}

/// Whether one custom presentation state is set on an element.
///
/// A name nothing has interned yet is a state no element can have, so it
/// answers `false` without interning it: reading is not how a state comes into
/// being.
pub fn presentation_state(
    state: &MountedUiInstance,
    element: UiElementId,
    state_name: &str,
) -> Result<bool, UiCommandError> {
    let node = element_of(state, element)?;
    Ok(acacia_ui_style::custom_state_id(state_name)
        .is_some_and(|custom_state| state.custom_state_at(node, custom_state)))
}

/// The semantic command an invocation on `node_index` stands for: the nearest
/// authored `command="--<name>"` at or above it (`--` stripped).
pub fn action_id_for_node(dom: &DomTree, node_index: u32) -> Option<UiActionId> {
    action_owner_for_node(dom, node_index).map(|(_, action)| action)
}

pub fn action_owner_for_node(dom: &DomTree, node_index: u32) -> Option<(u32, UiActionId)> {
    let mut current = Some(node_index);
    while let Some(index) = current {
        let node = dom.nodes.get(index as usize)?;
        if let Some(command) = node.attribute("command")
            && let Some(action) = command.trim().strip_prefix("--")
        {
            let id = UiActionId::from_name(action);
            if !id.is_zero() {
                return Some((index, id));
            }
        }
        current = node.parent;
    }
    None
}

#[cfg(test)]
#[path = "tests/presentation/mod.rs"]
mod tests;
