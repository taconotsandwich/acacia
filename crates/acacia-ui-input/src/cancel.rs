//! What a window that lost focus lets go of.
//!
//! Losing focus hands the keyboard to another window, so a field there stops
//! composing and stops waiting for a paste. Pointers stay held until release.

use super::*;

/// Let go of the keyboard on every canvas among `canvases`: the focused field
/// drops the text it was composing, and no clipboard read is awaited.
pub(super) fn keyboard(world: &mut World, canvases: &[Entity]) {
    for &entity in canvases {
        UIDocumentStore::with_instance_mut(world, entity, |world, state| {
            let focused = state.focused_node.filter(|&node| {
                let views = UIWorldViews::new(world);
                control_kind(views.tree(state), node) == Some(ControlKind::TextInput)
            });
            if let Some(focused) = focused {
                field_edit::clear_text_composition(world, state, focused);
            }
            state.pending_paste = None;
        });
    }
}
