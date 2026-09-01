use acacia_ui_api::{UiActionId, UiPropertyId};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::longhand_css_name;

use crate::{DomTree, UICanvasState};

/// Why a presentation mutation was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiPresentationRefusal {
    /// No mounted node carries the authored element id.
    UnknownElement,
    /// The identifier names no canonical longhand. Shorthands are expanded
    /// before the cascade, so they never receive an identifier and can never be
    /// a runtime mutation target.
    NotALonghand,
}

pub fn set_presentation_text(
    state: &mut UICanvasState,
    authored_id: &str,
    value: &str,
) -> Option<bool> {
    let index = find_authored_node(&state.dom, authored_id)?;
    let changed = state.dom.direct_text_content(index).as_deref() != Some(value);
    if changed {
        let text_node = state.dom.set_text_content(index, value);
        state.dom.mark_dirty(
            text_node,
            DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY,
        );
        state.dom.nodes[index as usize]
            .dirty
            .insert(DirtyFlags::PAINT_DIRTY);
    }
    Some(changed)
}

/// Write one canonical longhand onto an authored element, as if the author had
/// written it inline. `value` is re-parsed by the cascade, so anything the
/// stylesheet parser accepts for that longhand is accepted here; an empty value
/// clears the runtime override.
///
/// Returns whether the mutation changed anything.
pub fn set_presentation_style(
    state: &mut UICanvasState,
    authored_id: &str,
    property: UiPropertyId,
    value: &str,
) -> Result<bool, UiPresentationRefusal> {
    let css_name = longhand_css_name(property).ok_or(UiPresentationRefusal::NotALonghand)?;
    let index =
        find_authored_node(&state.dom, authored_id).ok_or(UiPresentationRefusal::UnknownElement)?;
    let attribute = format!("style:{css_name}");
    let node = &mut state.dom.nodes[index as usize];
    let existing = node
        .attributes
        .iter()
        .position(|(name, _)| name == &attribute);
    let changed = match (existing, value.is_empty()) {
        (None, true) => false,
        (Some(slot), true) => {
            node.attributes.remove(slot);
            true
        }
        (Some(slot), false) if node.attributes[slot].1 == value => false,
        (Some(slot), false) => {
            node.attributes[slot].1 = value.to_owned();
            true
        }
        (None, false) => {
            node.attributes.push((attribute, value.to_owned()));
            true
        }
    };
    if changed {
        state.dom.mark_dirty(
            index,
            DirtyFlags::STYLE_DIRTY | DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY,
        );
    }
    Ok(changed)
}

pub fn set_presentation_class(
    state: &mut UICanvasState,
    authored_id: &str,
    class_name: &str,
    enabled: bool,
) -> Option<bool> {
    let index = find_authored_node(&state.dom, authored_id)?;
    let node = &mut state.dom.nodes[index as usize];
    let existing = node.classes.iter().position(|class| class == class_name);
    let changed = match (existing, enabled) {
        (None, true) => {
            node.classes.push(class_name.to_owned());
            true
        }
        (Some(slot), false) => {
            node.classes.remove(slot);
            true
        }
        _ => false,
    };
    if changed {
        state.dom.mark_dirty(
            index,
            DirtyFlags::STYLE_DIRTY | DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY,
        );
    }
    Some(changed)
}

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

fn find_authored_node(dom: &DomTree, authored_id: &str) -> Option<u32> {
    dom.nodes
        .iter()
        .position(|node| {
            node.attribute("data-acacia-id") == Some(authored_id)
                || node.id.as_deref() == Some(authored_id)
        })
        .map(|index| index as u32)
}

#[cfg(test)]
#[path = "tests/presentation/mod.rs"]
mod tests;
