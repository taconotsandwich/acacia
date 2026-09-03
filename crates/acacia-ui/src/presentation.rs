//! Presentation mutations addressed by authored element id.
//!
//! Every write here is one of the mounted instance's own writes, reached by
//! name instead of by handle: the authored id names a node, and the instance
//! decides what the write costs and whether it is allowed at all. Nothing in
//! this module touches the document, so a second canvas mounting the same
//! document is unaffected by any of it.

use acacia_ui_api::{UiActionId, UiPropertyId};

use crate::mounted::UiHandleRefusal;
use crate::{DomTree, MountedUiInstance};

/// Why a presentation mutation was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiPresentationRefusal {
    /// No mounted node carries the authored element id.
    UnknownElement,
    /// The identifier names no canonical longhand. Shorthands are expanded
    /// before the cascade, so they never receive an identifier and can never be
    /// a runtime mutation target.
    NotALonghand,
    /// The longhand's own grammar rejects the value. A refused value is never
    /// stored, so a script is told rather than left waiting for a change that
    /// the cascade would silently drop.
    UnsupportedValue,
    /// The element holds no writable text slot: it has element children, or
    /// several authored runs, so there is no single run a write could replace
    /// without deleting what the author wrote.
    NotWritableText,
}

impl From<UiHandleRefusal> for UiPresentationRefusal {
    fn from(refusal: UiHandleRefusal) -> Self {
        match refusal {
            // A name is resolved against this instance immediately before the
            // write, so a handle can be neither stale nor foreign by the time
            // one of these reaches here.
            UiHandleRefusal::Stale | UiHandleRefusal::ForeignInstance => Self::UnknownElement,
            UiHandleRefusal::NotWritableText => Self::NotWritableText,
            UiHandleRefusal::NotALonghand => Self::NotALonghand,
            UiHandleRefusal::UnsupportedValue => Self::UnsupportedValue,
        }
    }
}

/// Replace the text of an authored element's writable text slot.
///
/// Returns whether the mutation changed anything.
pub fn set_presentation_text(
    state: &mut MountedUiInstance,
    authored_id: &str,
    value: &str,
) -> Result<bool, UiPresentationRefusal> {
    let index = state
        .find_authored_node(authored_id)
        .ok_or(UiPresentationRefusal::UnknownElement)?;
    state.write_text_at(index, value).map_err(Into::into)
}

/// Write one canonical longhand onto an authored element, as if the author had
/// written it inline. `value` is checked against that longhand's own grammar --
/// the one the cascade parses with -- so a value this runtime cannot honor is
/// refused here instead of being stored and dropped later. An empty value
/// clears the runtime override.
///
/// Returns whether the mutation changed anything.
pub fn set_presentation_style(
    state: &mut MountedUiInstance,
    authored_id: &str,
    property: UiPropertyId,
    value: &str,
) -> Result<bool, UiPresentationRefusal> {
    let index = state
        .find_authored_node(authored_id)
        .ok_or(UiPresentationRefusal::UnknownElement)?;
    state
        .write_style_at(index, property, value)
        .map_err(Into::into)
}

/// Add or remove one class on an authored element.
///
/// Returns whether the mutation changed anything.
pub fn set_presentation_class(
    state: &mut MountedUiInstance,
    authored_id: &str,
    class_name: &str,
    enabled: bool,
) -> Result<bool, UiPresentationRefusal> {
    let index = state
        .find_authored_node(authored_id)
        .ok_or(UiPresentationRefusal::UnknownElement)?;
    Ok(state.write_class_at(index, class_name, enabled))
}

/// The semantic command a click on `node_index` stands for: the nearest
/// authored `data-action` at or above it.
pub fn action_id_for_node(dom: &DomTree, node_index: u32) -> Option<UiActionId> {
    let mut current = Some(node_index);
    while let Some(index) = current {
        let node = dom.nodes.get(index as usize)?;
        if let Some(action) = node.attribute("data-action") {
            let id = UiActionId::from_name(action);
            if !id.is_zero() {
                return Some(id);
            }
        }
        current = node.parent;
    }
    None
}

#[cfg(test)]
#[path = "tests/presentation/mod.rs"]
mod tests;
