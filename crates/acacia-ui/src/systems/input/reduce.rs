//! The state changes an interaction makes.
//!
//! A pointer press, an arrow key and a platform accessibility client all end in
//! the same few changes to the mounted instance. They live here so there is one
//! of each: focus is seated the same way whoever asked, and a control's value
//! changes through the same write whether a mouse dragged it or a screen reader
//! set it. Publishing what happened stays with the caller, which knows what it
//! was reacting to.

use super::*;

/// The control focus settles on when the interaction started at `from`: only a
/// text input or a slider holds keyboard focus today, and a press inside one of
/// their parts focuses the control rather than the part.
pub(crate) fn focus_target(view: MountedDom<'_>, from: u32) -> Option<u32> {
    nearest_interactive_control(view, from).filter(|&idx| {
        matches!(
            control_kind(view, idx),
            Some(ControlKind::TextInput | ControlKind::Slider)
        )
    })
}

/// Seat keyboard focus on `target`, or clear it with `None`.
///
/// Reports the focus it replaced when focus actually moved, so a caller
/// publishes one blur and one focus per move rather than one per frame. An open
/// composition belongs to the control that was focused, so it is closed here.
pub(crate) fn seat_focus(
    state: &mut MountedUiInstance,
    target: Option<u32>,
) -> Option<Option<u32>> {
    if state.focused_node == target {
        return None;
    }
    text_edit::clear_text_composition(state);
    if let Some(previous) = state.focused_node {
        // Whatever was being typed there is finished; coming back to it later
        // starts a transaction of its own.
        seal_history(state, previous);
        state.mark_dirty(previous, DirtyFlags::PAINT_DIRTY);
    }
    // A control that gains focus starts with nothing selected and waiting for
    // nothing; whatever seats the caret afterwards -- the press that focused
    // it, or a caret write -- places it.
    state.selection = TextSelection::default();
    state.pending_paste = None;
    if let Some(next) = target {
        state.mark_dirty(next, DirtyFlags::PAINT_DIRTY);
    }
    let previous = state.focused_node;
    state.focused_node = target;
    Some(previous)
}

/// Replace a text input's committed text, reporting the text it now holds when
/// that changed.
///
/// This is the write committed platform text already takes, so a control with
/// no writable text slot keeps what it was authored with here too. An open
/// composition is uncommitted text about to be replaced, so it is dropped.
pub(crate) fn replace_text(
    state: &mut MountedUiInstance,
    control: u32,
    text: &str,
) -> Option<String> {
    if state.direct_text_content(control).as_deref() == Some(text) {
        return None;
    }
    text_edit::clear_text_composition(state);
    if state.write_text_at(control, text).is_err() {
        return None;
    }
    state.selection = TextSelection::collapsed(text.len());
    Some(text.to_owned())
}
