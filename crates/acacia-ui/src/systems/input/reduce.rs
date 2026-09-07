//! The state changes an interaction makes.
//!
//! A pointer press, an arrow key and a platform accessibility client all end in
//! the same few changes to the mounted instance. They live here so there is one
//! of each: focus is seated the same way whoever asked, and a control's value
//! changes through the same write whether a mouse dragged it or a screen reader
//! set it. Publishing what happened stays with the caller, which knows what it
//! was reacting to.

use super::*;

/// The element focus settles on when the interaction started at `from`: the
/// nearest one able to hold focus, so a press inside a control's part focuses
/// the control rather than the part, and a press on decoration inside a
/// focusable panel focuses the panel.
pub(crate) fn focus_target(view: MountedDom<'_>, from: u32) -> Option<u32> {
    let mut current = Some(from);
    while let Some(node) = current {
        if focus::is_focusable(view, node) {
            return Some(node);
        }
        current = view.parent(node);
    }
    None
}

/// Seat keyboard focus on `target`, or clear it with `None`.
///
/// Reports the focus it replaced when focus actually moved, so a caller
/// publishes one blur and one focus per move rather than one per frame. An open
/// composition belongs to the control that was focused, so it is closed here.
///
/// `modality` records what moved focus, which is what tells focus a person
/// navigated to from focus a pointer put somewhere. Whether focus may move
/// here at all is the caller's question: `focus::may_take` answers it for an
/// interaction, while a scope settling its own focus is never refused.
pub(crate) fn seat_focus(
    state: &mut MountedUiInstance,
    target: Option<u32>,
    modality: UiFocusModality,
) -> Option<Option<u32>> {
    let logical = target.and_then(|node| state.collection_focus_at(node));
    let logical_changed = state.logical_focus != logical;
    state.logical_focus = logical;
    if state.focused_node == target {
        return logical_changed.then_some(target);
    }
    state.focus_modality = modality;
    if let Some(previous) = state.focused_node {
        // Whatever was being typed there is finished, and nothing stays
        // selected in a field that is not focused; coming back to it later
        // starts a transaction of its own.
        text_edit::blur_field(state, previous);
        state.mark_dirty(previous, DirtyFlags::PAINT_DIRTY);
    }
    // A control that gains focus starts with nothing selected and waiting for
    // nothing; whatever seats the caret afterwards -- the press that focused
    // it, or a caret write -- places it.
    state.pending_paste = None;
    if let Some(next) = target {
        text_edit::blur_field(state, next);
        state.mark_dirty(next, DirtyFlags::PAINT_DIRTY);
    }
    let previous = state.focused_node;
    state.focused_node = target;
    // Focus anything but a pointer seated is always worth advertising:
    // whoever moved it cannot see where it went. Focus a pointer seated is
    // not, because the press said where -- except on a control that is about
    // to receive typed characters, which has to show where they will go.
    state.focus_visible = target.is_some_and(|node| {
        modality != UiFocusModality::Pointer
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
        if pressed == Some(idx) || controls::select::is_active(state.view(), idx) {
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
    text_edit::clear_text_composition(state, control);
    text_edit::apply_op(state, control, TextFieldOp::SelectAll);
    if text.is_empty() {
        text_edit::edit(
            state,
            control,
            TextFieldOp::Keys(TextEditKeys {
                delete: true,
                ..TextEditKeys::default()
            }),
        )
    } else {
        text_edit::edit(state, control, TextFieldOp::Commit(text))
    }
}
