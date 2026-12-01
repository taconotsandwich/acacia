//! What a window that lost focus lets go of.
//!
//! Losing focus hands the keyboard to another window, so a field there stops
//! composing and stops waiting for a paste. Pointers stay held until release.

use super::*;

/// Let go of the keyboard on every canvas among `canvases`: the focused field
/// drops the text it was composing, and no clipboard read is awaited.
pub(super) fn keyboard(world: &World, canvases: &[acacia_core::Entity]) {
    let resources = world.resources();
    let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
        return;
    };
    for &entity in canvases {
        let Some(state) = store.get_mut(entity) else {
            continue;
        };
        if let Some(focused) = state
            .focused_node
            .filter(|&node| control_kind(state.view(), node) == Some(ControlKind::TextInput))
        {
            field_edit::clear_text_composition(state, focused);
        }
        state.pending_paste = None;
    }
}
