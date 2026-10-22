//! The state changes an interaction makes.
//!
//! A pointer press, an arrow key and a platform accessibility client all end in
//! the same few changes to the mounted instance. They live here so there is one
//! of each: focus is seated the same way whoever asked, and a control's value
//! changes through the same write whether a mouse dragged it or a screen reader
//! set it. Publishing what happened stays with the caller, which knows what it
//! was reacting to.

use acacia_ui_style::StateReach;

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

/// What a press at `from` clicks once it lets go: the nearest control or
/// `data-action` owner it is part of, so a press on a button's label that lets
/// go over its icon clicks the button, or `from` itself, part of neither. A
/// split view holds its panes rather than being made of them, so what they
/// hold is no part of it.
pub(crate) fn click_owner(view: MountedDom<'_>, from: u32) -> u32 {
    let mut current = Some(from);
    while let Some(node) = current {
        let control = control_kind(view, node).filter(|kind| *kind != ControlKind::SplitView);
        if control.is_some() || view.node(node).attribute("data-action").is_some() {
            return node;
        }
        current = view.parent(node);
    }
    from
}

/// The element a press at `from` focuses, if the press moves focus at all.
///
/// Slint's focus rules: a press focuses what takes focus on a click -- a text
/// field, a slider, a select, an element written to hold focus -- and nothing
/// else. Its buttons, toggles, radios and tabs keep their focus scope out of
/// the press, so a press on one moves focus nowhere, and a press on an open
/// popup moves it to nothing the popup was written inside. Where nothing takes
/// focus, it stays where it was: a press never clears it.
///
/// An element written `focusable="false"` takes the press the way Slint's
/// touch area does, so the press reaches no focus scope it sits in either.
pub(crate) fn press_target(view: MountedDom<'_>, from: u32) -> Option<u32> {
    let mut current = Some(from);
    while let Some(node) = current {
        if matches!(
            control_kind(view, node),
            Some(
                ControlKind::Button
                    | ControlKind::Toggle
                    | ControlKind::Radio
                    | ControlKind::Tab
                    | ControlKind::FoldoutHeader
            )
        ) {
            return None;
        }
        if focus::is_focusable(view, node) {
            return Some(node);
        }
        if focus::written_unfocusable(view, node) || view.is_open_popup(node) {
            return None;
        }
        current = view.parent(node);
    }
    None
}

/// What a focus move keeps of the selections on either side of it.
///
/// Slint's text input keeps its selection and caret through focus a popup
/// takes and hands back. A modal scope is that popup here: the field it takes
/// focus from is set aside, and the field it hands focus back to finds its
/// selection and caret where it left them. Any other move clears both, so a
/// field focused anew starts with nothing selected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FocusHandoff {
    /// The field focus leaves is set aside for a scope that hands it back.
    pub(crate) set_aside: bool,
    /// The field focus lands on is one a scope handed it back to.
    pub(crate) handed_back: bool,
}

impl FocusHandoff {
    /// Focus leaves for a scope that hands it back.
    pub(crate) const SET_ASIDE: Self = Self {
        set_aside: true,
        handed_back: false,
    };
    /// Focus comes back from a scope that took it.
    pub(crate) const HANDED_BACK: Self = Self {
        set_aside: false,
        handed_back: true,
    };
}

/// Seat keyboard focus on `target`, or clear it with `None`, as a new focus:
/// nothing stays selected in the field focus leaves, and the field it lands
/// on starts with nothing selected.
pub(crate) fn seat_focus(
    state: &mut MountedUiInstance,
    target: Option<u32>,
    modality: UiFocusModality,
) -> Option<Option<u32>> {
    hand_focus(state, target, modality, FocusHandoff::default())
}

/// Seat keyboard focus on `target`, or clear it with `None`, keeping what
/// `handoff` says of the selections on either side.
///
/// Reports the focus it replaced when focus actually moved, so a caller
/// publishes one blur and one focus per move rather than one per frame. An open
/// composition belongs to the control that was focused, so it is closed here.
///
/// `modality` records what moved focus, which is what tells focus a person
/// navigated to from focus a pointer put somewhere. Whether focus may move
/// here at all is the caller's question: `focus::may_take` answers it for an
/// interaction, while a scope settling its own focus is never refused.
pub(crate) fn hand_focus(
    state: &mut MountedUiInstance,
    target: Option<u32>,
    modality: UiFocusModality,
    handoff: FocusHandoff,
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
        // selected in a field that is not focused unless focus is coming back
        // to it; coming back to it later starts a transaction of its own.
        if handoff.set_aside {
            text_edit::set_aside_field(state, previous);
        } else {
            text_edit::blur_field(state, previous);
        }
        state.mark_dirty(previous, DirtyFlags::PAINT_DIRTY);
    }
    // A control that gains focus anew starts with nothing selected and waiting
    // for nothing; whatever seats the caret afterwards -- the press that
    // focused it, or a caret write -- places it.
    state.pending_paste = None;
    if let Some(next) = target {
        if handoff.handed_back {
            text_edit::resume_field(state, next);
        } else {
            text_edit::blur_field(state, next);
        }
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
/// whichever event happened to move them. A changed state restyles only as
/// far as the rules that read it reach, which is what keeps a pointer
/// crossing a document from restyling all of it.
///
/// `pressed` is the node this window's pointer is holding on this canvas, or
/// `None` where it holds nothing here: a press binds a pointer rather than a
/// canvas, so the canvas has no pressed node of its own to ask.
///
/// `:hover`, `:active` and `:focus-within` hold on their node and on every
/// node it sits inside, which is how HTML's "Pseudo-classes" defines each of
/// them: a row is hovered while the pointer is on its label, and pressed
/// while the label is.
pub(crate) fn refresh_pseudo_states(
    state: &mut MountedUiInstance,
    hovered: Option<u32>,
    pressed: Option<u32>,
) {
    // Each line of ancestors is walked once here rather than asked about node
    // by node below.
    let mut lines = vec![PseudoState::empty(); state.node_count()];
    for (from, flag) in [
        (hovered, PseudoState::HOVER),
        (pressed, PseudoState::ACTIVE),
        (state.focused_node, PseudoState::FOCUS_WITHIN),
    ] {
        let mut climb = from;
        while let Some(node) = climb {
            lines[node as usize] |= flag;
            climb = state.dom().nodes[node as usize].parent;
        }
    }

    for (i, &line) in lines.iter().enumerate() {
        let idx = i as u32;
        let mut new_state = line;

        if controls::select::is_active(state.view(), idx) {
            new_state |= PseudoState::ACTIVE;
        }
        if state.focused_node == Some(idx) {
            new_state |= PseudoState::FOCUS;
            if state.focus_visible {
                new_state |= PseudoState::FOCUS_VISIBLE;
            }
        }

        if state.nodes[i].pseudo_state != new_state {
            let changed = state.nodes[i].pseudo_state ^ new_state;
            state.nodes[i].pseudo_state = new_state;
            state.structural_readers.input_changed(idx);
            let reach =
                acacia_ui_style::state_flip_reach(&state.view(), &state.stylesheets, idx, changed);
            let from = match reach {
                StateReach::Nowhere => None,
                StateReach::Itself | StateReach::Within => Some(idx),
                // The siblings after it share its parent, the nearest node
                // holding all of them.
                StateReach::Beside => Some(state.dom().nodes[i].parent.unwrap_or(idx)),
            };
            if let Some(from) = from {
                state.mark_dirty(from, DirtyFlags::STYLE_DIRTY);
            }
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
