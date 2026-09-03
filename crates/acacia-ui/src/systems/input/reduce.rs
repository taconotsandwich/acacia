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

/// How focus arrived, which is what decides whether the control advertises it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FocusSeat {
    /// A pointer press put focus here.
    Pointer,
    /// A key press, or the platform on a reader's behalf, put focus here.
    Keyboard,
}

/// Seat keyboard focus on `target`, or clear it with `None`.
///
/// Reports the focus it replaced when focus actually moved, so a caller
/// publishes one blur and one focus per move rather than one per frame. An open
/// composition belongs to the control that was focused, so it is closed here.
pub(crate) fn seat_focus(
    state: &mut MountedUiInstance,
    target: Option<u32>,
    seat: FocusSeat,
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
    // Focus a key press seated is always worth advertising: whoever moved it
    // cannot see where it went. Focus a pointer seated is not, because the
    // press said where -- except on a control that is about to receive typed
    // characters, which has to show where they will go.
    state.focus_visible = target.is_some_and(|node| {
        seat == FocusSeat::Keyboard
            || control_kind(state.view(), node) == Some(ControlKind::TextInput)
    });
    Some(previous)
}

/// Recompute every node's interaction state from what the pointer and focus
/// are doing, and restyle the nodes whose answer changed.
///
/// Every one of these states is a fact about the frame rather than about the
/// element, so they are settled in one pass instead of being written by
/// whichever event happened to move them. Only a node whose state actually
/// changed is marked, which is what keeps a pointer crossing a document from
/// restyling all of it.
///
/// `pressed` is the node this window's pointer is holding on this canvas, or
/// `None` where it holds nothing here: a press binds a pointer rather than a
/// canvas, so the canvas has no pressed node of its own to ask.
pub(crate) fn refresh_pseudo_states(
    state: &mut MountedUiInstance,
    hovered: Option<u32>,
    pressed: Option<u32>,
) {
    // `:focus-within` holds on the focused node and on everything it sits
    // inside, so the ancestors are walked once here rather than asked about
    // node by node below.
    let mut focus_line: Vec<u32> = Vec::new();
    let mut climb = state.focused_node;
    while let Some(node) = climb {
        focus_line.push(node);
        climb = state.dom().nodes[node as usize].parent;
    }

    for i in 0..state.node_count() {
        let idx = i as u32;
        let mut new_state = PseudoState::empty();

        if hovered == Some(idx) {
            new_state |= PseudoState::HOVER;
        }
        if pressed == Some(idx) {
            new_state |= PseudoState::ACTIVE;
        }
        if state.focused_node == Some(idx) {
            new_state |= PseudoState::FOCUS;
            if state.focus_visible {
                new_state |= PseudoState::FOCUS_VISIBLE;
            }
        }
        if focus_line.contains(&idx) {
            new_state |= PseudoState::FOCUS_WITHIN;
        }

        if state.nodes[i].pseudo_state != new_state {
            state.nodes[i].pseudo_state = new_state;
            state.mark_dirty(idx, DirtyFlags::STYLE_DIRTY);
        }
    }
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
