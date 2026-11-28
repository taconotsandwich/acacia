//! What a window that lost focus lets go of.
//!
//! Losing focus hands the keyboard to another window, so a field there stops
//! composing and stops waiting for a paste. The pointer is another matter: a
//! press held through the loss stays held, and the capture, drag, pan or bar
//! it drives goes on, as Slint keeps a press through `set_active(false)`.
//! `acacia-window` reports its release here when the platform does, and ends
//! it outside when the platform may never report one.

use super::*;

/// Whether `window` lost focus inside this frame.
pub(super) fn focus_lost(world: &World, window: WindowId) -> bool {
    world
        .get_resource::<acacia_window::WindowInputFrames>()
        .and_then(|frames| frames.get(window).map(|frame| frame.focus_lost()))
        .unwrap_or(false)
}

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
