//! The typed presentation surface of one mounted instance.
//!
//! Every entry point here names an element by the identity the instance handed
//! out, reads or writes one facet of it, and answers a refusal from the closed
//! `UICommandError` set the canonical command manifest fixes. Nothing here
//! touches the document, so a second canvas mounting the same document is
//! unaffected by any of it, and nothing here changes topology: an element the
//! author did not write cannot be reached, created or deleted through this
//! surface.

pub mod binding;
pub mod collection;
mod collection_focus;
pub use collection_focus::try_presentation_collection_focus;
mod draw;
pub use draw::{DRAW_ELEMENT, UIDrawItem, presentation_draw_list, replace_presentation_draw_list};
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
mod value_number;

use acacia_ui_api::{UIActionId, UICommandError, UIElementId, UIStateId};

use crate::mounted::UIHandleRefusal;
use crate::{DomTree, MountedUIInstance, UIDocumentStore};

pub use binding::{
    UIBindingValue, UIBindingWrite, apply_presentation_bindings, presentation_binding, set_presentation_binding,
};
pub use collection::{apply_presentation_collection_diff, presentation_collection, replace_presentation_collection};
pub use focus::{FocusPath, focus_paths};
pub use focus::{clear_presentation_focus, move_presentation_focus, presentation_focus_within, try_presentation_focus};
pub use geometry::{presentation_element_rect, presentation_hit_test_window};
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
pub use value_number::{presentation_value_as_number, set_presentation_value_as_number};

impl From<UIHandleRefusal> for UICommandError {
    /// The mounted layer refuses in its own terms; every caller of this surface
    /// is answered from the one closed set, so a refusal is always something a
    /// script can branch on rather than a message it has to read.
    fn from(refusal: UIHandleRefusal) -> Self {
        match refusal {
            UIHandleRefusal::Stale => Self::StaleGeneration,
            UIHandleRefusal::ForeignInstance => Self::UnknownElement,
            // Replacing the text of an element that holds element children or
            // several authored runs would delete what the author wrote, which
            // is the one thing this surface never does.
            UIHandleRefusal::NotWritableText => Self::TopologyMutation,
            UIHandleRefusal::NotALonghand => Self::PropertyNotWritable,
            UIHandleRefusal::UnsupportedValue => Self::WrongValueKind,
        }
    }
}

/// The canvas whose mount answers for `element`.
/// Slot ranges are unique, and a known slot at another generation is stale.
pub fn element_owner(store: &UIDocumentStore, element: UIElementId) -> Result<acacia_core::Entity, UICommandError> {
    let mut stale = false;
    for (&canvas, state) in store.iter() {
        match state.resolve(element) {
            Ok(_) => return Ok(canvas),
            Err(UIHandleRefusal::ForeignInstance) => continue,
            Err(_) => stale = true,
        }
    }
    if stale {
        return Err(UICommandError::StaleGeneration);
    }
    Err(UICommandError::UnknownElement)
}

/// The node `element` names on this instance, or why it names none.
pub fn element_of(state: &MountedUIInstance, element: UIElementId) -> Result<u32, UICommandError> {
    state.resolve(element).map_err(Into::into)
}

/// The text of an element's writable text slot.
///
/// An element holds one when the document holds a single run for it, or none
/// at all; one with element children or several runs holds no slot and has no
/// text to answer with.
pub fn presentation_text(state: &MountedUIInstance, element: UIElementId) -> Result<String, UICommandError> {
    let node = element_of(state, element)?;
    if state.text_slot_of(node).is_none() {
        return Err(UICommandError::WrongValueKind);
    }
    Ok(state.direct_text_content(node).unwrap_or_default())
}

/// Replace the text of an element's writable text slot.
///
/// Returns whether the mutation changed anything.
pub fn set_presentation_text(
    state: &mut MountedUIInstance,
    element: UIElementId,
    value: &str,
) -> Result<bool, UICommandError> {
    let node = element_of(state, element)?;
    let changed = {
        let mut live = state.live_node_mut(node).ok_or(UIHandleRefusal::Stale)?;
        live.write_text(value).map_err(UICommandError::from)?
    };
    crate::systems::controls::field_edit::sync_committed_baseline(state, node);
    Ok(changed)
}

/// Add or remove one class on an element.
///
/// Returns whether the mutation changed anything.
pub fn set_presentation_class(
    state: &mut MountedUIInstance,
    element: UIElementId,
    class_name: &str,
    enabled: bool,
) -> Result<bool, UICommandError> {
    let node = element_of(state, element)?;
    let mut live = state.live_node_mut(node).ok_or(UIHandleRefusal::Stale)?;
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
    state: &mut MountedUIInstance,
    element: UIElementId,
    state_name: &str,
    enabled: bool,
) -> Result<bool, UICommandError> {
    let node = element_of(state, element)?;
    let custom_state: UIStateId = acacia_ui_style::intern_custom_state(state_name);
    let mut live = state.live_node_mut(node).ok_or(UIHandleRefusal::Stale)?;
    Ok(live.write_custom_state(custom_state, enabled))
}

/// Whether one custom presentation state is set on an element.
///
/// A name nothing has interned yet is a state no element can have, so it
/// answers `false` without interning it: reading is not how a state comes into
/// being.
pub fn presentation_state(
    state: &MountedUIInstance,
    element: UIElementId,
    state_name: &str,
) -> Result<bool, UICommandError> {
    let node = element_of(state, element)?;
    Ok(acacia_ui_style::custom_state_id(state_name)
        .is_some_and(|custom_state| state.custom_state_at(node, custom_state)))
}

/// The semantic command an invocation on `node_index` stands for: the nearest
/// authored `command="--<name>"` at or above it, named with its `--`.
pub fn action_id_for_node(dom: &DomTree, node_index: u32) -> Option<UIActionId> {
    action_owner_for_node(dom, node_index).map(|(_, action)| action)
}

pub fn action_owner_for_node(dom: &DomTree, node_index: u32) -> Option<(u32, UIActionId)> {
    let mut current = Some(node_index);
    while let Some(index) = current {
        let node = dom.nodes.get(index as usize)?;
        if let Some(command) = node.attribute("command") {
            let trimmed = command.trim();
            if trimmed.strip_prefix("--").is_some_and(|name| !name.is_empty()) {
                return Some((index, UIActionId::from_name(trimmed)));
            }
            if !trimmed.is_empty() {
                return None;
            }
        }
        if node.attribute("commandfor").is_some_and(|v| !v.trim().is_empty()) {
            return None;
        }
        if node.tag == "button" && !node.parent.is_some_and(|p| dom.nodes[p as usize].tag == "select") {
            return None;
        }
        current = node.parent;
    }
    None
}

#[cfg(test)]
#[path = "tests/presentation/mod.rs"]
mod tests;
