//! The state changes an interaction makes.
//!
//! A pointer press, an arrow key and a platform accessibility client all end in
//! the same few changes to the mounted instance. They live here so there is one
//! of each: a control's value changes through the same write whether a mouse
//! dragged it or a screen reader set it, as focus is seated through the focus
//! model's one seat whoever asked. Publishing what happened stays with the
//! caller, which knows what it was reacting to.

use acacia_ui_style::StateReach;
use acacia_ui_text::{TextAffinity, TextSelection};

use super::*;

/// The nearest control, `command`/`commandfor`, or popup owner whose
/// containment boundary `from` sits inside, if any. A split view holds its
/// panes rather than being made of them, so what they hold is no part of it.
/// A popup is a top-layer boundary, so a press inside one or on its backdrop
/// never clicks an ancestor behind it when released outside or after dismissal.
pub(crate) fn click_owner_requiring_containment(view: MountedDom<'_>, from: u32) -> Option<u32> {
    if let Some(owner) = controls::nearest_activatable_ancestor(view, from)
        .filter(|&owner| control_kind(view, owner) != Some(ControlKind::SplitView))
    {
        return Some(owner);
    }
    let mut current = Some(from);
    while let Some(node) = current {
        if acacia_ui_mount::popup::authored::tag(view, node).is_some() {
            return Some(node);
        }
        current = view.parent(node);
    }
    None
}

/// The lowest common element ancestor containing both `a` and `b` in the
/// mounted DOM, if both share an element ancestor.
pub(crate) fn lowest_common_ancestor(view: MountedDom<'_>, a: u32, b: u32) -> Option<u32> {
    let mut ancestors = Vec::new();
    let mut current = Some(a);
    while let Some(node) = current {
        if view.node(node).is_element() {
            ancestors.push(node);
        }
        current = view.parent(node);
    }
    let mut current = Some(b);
    while let Some(node) = current {
        if view.node(node).is_element() && ancestors.contains(&node) {
            return Some(node);
        }
        current = view.parent(node);
    }
    None
}

/// What a pointer press at `from` should do to keyboard focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PressFocus {
    /// Focus this element with pointer modality.
    Focus(u32),
    /// Preserve existing focus (explicit `acacia-focusable="false"` or inside an open
    /// popup, so toolbar buttons and popup items do not steal focus).
    Preserve,
    /// Neither `from` nor any ancestor accepts focus, so a primary press
    /// clears focus on an unlocked window.
    Blur,
}

/// How a press at `from` affects keyboard focus:
/// - Any enabled focusable control (including buttons, toggles, radios, tabs,
///   and disclosure summaries) or focusable element focuses with pointer modality.
/// - A press on a `<label>` delegates focus targeting to its enabled,
///   displayed labeled control.
/// - An element written `acacia-focusable="false"` or an open popup boundary stops
///   the walk and preserves the current focus.
/// - Reaching the root without encountering a focusable or focus-preserving
///   element blurs focus on a primary press.
pub(crate) fn press_focus(view: MountedDom<'_>, from: u32) -> PressFocus {
    if let Some(labeled) = controls::label::activatable_target(view, from) {
        return press_focus(view, labeled);
    }
    let mut current = Some(from);
    while let Some(node) = current {
        if focus::is_focusable(view, node) {
            return PressFocus::Focus(node);
        }
        if focus::written_unfocusable(view, node) || view.is_open_popup(node) {
            return PressFocus::Preserve;
        }
        current = view.parent(node);
    }
    PressFocus::Blur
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
pub(crate) fn refresh_pseudo_states(state: &mut MountedUiInstance, hovered: Option<u32>, pressed: Option<u32>) {
    // Each line of ancestors is walked once here rather than asked about node
    // by node below.
    let mut lines = vec![PseudoState::empty(); state.node_count()];
    {
        let view = state.view();
        let hovered_label = hovered.and_then(|node| controls::label::activatable_target(view, node));
        let pressed_label = pressed.and_then(|node| controls::label::activatable_target(view, node));
        for (from, flag) in [
            (hovered, PseudoState::HOVER),
            (hovered_label, PseudoState::HOVER),
            (pressed, PseudoState::ACTIVE),
            (pressed_label, PseudoState::ACTIVE),
            (state.focused_node, PseudoState::FOCUS_WITHIN),
        ] {
            let mut climb = from;
            while let Some(node) = climb {
                lines[node as usize] |= flag;
                climb = view.live_node(node).and_then(|live| live.parent());
            }
        }
    }

    let mut changed_nodes: Vec<(u32, PseudoState, PseudoState)> = Vec::new();
    {
        let view = state.view();
        let focused = state.focused_node;
        let focus_visible = state.focus_visible;
        for live in view.live_nodes() {
            let idx = live.index();
            let mut new_state = lines[idx as usize];
            if controls::select::is_active(view, idx) {
                new_state |= PseudoState::ACTIVE;
            }
            if focused == Some(idx) {
                new_state |= PseudoState::FOCUS;
                if focus_visible {
                    new_state |= PseudoState::FOCUS_VISIBLE;
                }
            }
            let current = live.state().pseudo_state;
            if current != new_state {
                changed_nodes.push((idx, new_state, current ^ new_state));
            }
        }
    }

    for (idx, new_state, changed) in changed_nodes {
        if let Some(mut node) = state.live_node_mut(idx) {
            node.set_pseudo_state(new_state);
        }
        state.structural_readers.input_changed(idx);
        let reach = acacia_ui_style::state_flip_reach(&state.view(), &state.stylesheets, idx, changed);
        let from = match reach {
            StateReach::Nowhere => None,
            StateReach::Itself | StateReach::Within => Some(idx),
            // The siblings after it share its parent, the nearest node
            // holding all of them.
            StateReach::Beside => Some(state.view().live_node(idx).and_then(|n| n.parent()).unwrap_or(idx)),
        };
        if let Some(from) = from
            && let Some(mut target) = state.live_node_mut(from)
        {
            target.mark_dirty(DirtyFlags::STYLE_DIRTY);
        }
    }
}

/// Synchronise `::slider-thumb` interaction states (`:hover`, `:active`) on
/// range inputs so rules targeting `input::slider-thumb:hover` and
/// `input::slider-thumb:active` resolve and repaint as the pointer interacts
/// with the thumb.
pub(crate) fn refresh_slider_thumb_part_states(
    state: &mut MountedUiInstance,
    hovered: Option<u32>,
    pressed: Option<u32>,
    position: Option<[f32; 2]>,
) {
    let slot = acacia_ui_style::PseudoElement::SliderThumb;
    let active_slider = pressed
        .and_then(|node| nearest_interactive_control(state.view(), node))
        .filter(|&node| control_kind(state.view(), node) == Some(ControlKind::Slider));
    let hovered_slider = hovered
        .and_then(|node| nearest_interactive_control(state.view(), node))
        .filter(|&node| control_kind(state.view(), node) == Some(ControlKind::Slider));
    let point_on_thumb = |state: &MountedUiInstance, slider: u32| -> bool {
        let Some([x, y]) = position else {
            return false;
        };
        let Some(rect) = controls::slider_thumb_rect(state, slider) else {
            return false;
        };
        x >= rect.x && x <= rect.x + rect.width && y >= rect.y && y <= rect.y + rect.height
    };

    let mut targets: Vec<u32> = state.parts.owners_with_state(slot);
    for candidate in [active_slider, hovered_slider].into_iter().flatten() {
        if !targets.contains(&candidate) {
            targets.push(candidate);
        }
    }
    for slider in targets {
        let mut next = PseudoState::empty();
        if active_slider == Some(slider) {
            next |= PseudoState::ACTIVE;
            if point_on_thumb(state, slider) {
                next |= PseudoState::HOVER;
            }
        } else if hovered_slider == Some(slider) && point_on_thumb(state, slider) {
            next |= PseudoState::HOVER;
        }
        if state.parts.set_state(slider, slot, next)
            && let Some(mut live) = state.live_node_mut(slider)
        {
            live.mark_dirty(DirtyFlags::STYLE_DIRTY);
        }
    }
}

/// Replace a text input's committed text, reporting the text it now holds when
/// that changed.
///
/// This is the write committed platform text already takes, so a control with
/// no writable text slot keeps what it was authored with here too. An open
/// composition is uncommitted text about to be replaced, so it is dropped.
pub(crate) fn replace_text(state: &mut MountedUiInstance, control: u32, text: &str) -> Option<String> {
    if state.direct_text_content(control).as_deref() == Some(text) {
        return None;
    }
    field_edit::clear_text_composition(state, control);
    field_edit::apply_op(state, control, TextFieldOp::SelectAll);
    if text.is_empty() {
        field_edit::edit(
            state,
            control,
            TextFieldOp::Keys(TextEditKeys {
                delete: true,
                ..TextEditKeys::default()
            }),
        )
    } else {
        field_edit::edit(state, control, TextFieldOp::Commit(text))
    }
}

/// Move a text input's selection to `(anchor, focus)` through the field edit
/// path, clearing any open composition first.
pub(crate) fn set_text_selection(
    state: &mut MountedUiInstance,
    control: u32,
    anchor: (usize, TextAffinity),
    focus: (usize, TextAffinity),
) {
    field_edit::clear_text_composition(state, control);
    field_edit::apply_op(
        state,
        control,
        TextFieldOp::Place {
            offset: anchor.0,
            affinity: anchor.1,
            extend: false,
        },
    );
    field_edit::apply_op(
        state,
        control,
        TextFieldOp::Place {
            offset: focus.0,
            affinity: focus.1,
            extend: true,
        },
    );
}

/// Replace a text input's selected range with `text`, reporting the text it
/// now holds when that changed.
///
/// Runs through the same field edit path as keyboard input so undo history,
/// read-only checks, length limits and input filters match typing.
pub(crate) fn replace_selected_text(state: &mut MountedUiInstance, control: u32, text: &str) -> Option<String> {
    field_edit::clear_text_composition(state, control);
    if text.is_empty() {
        let value = state.direct_text_content(control).unwrap_or_default();
        let selection = state
            .text_field(control)
            .map_or_else(TextSelection::default, TextFieldState::selection)
            .clamped(&value);
        if selection.is_empty() {
            return None;
        }
        return field_edit::edit(
            state,
            control,
            TextFieldOp::Keys(TextEditKeys {
                delete: true,
                ..TextEditKeys::default()
            }),
        );
    }
    field_edit::edit(state, control, TextFieldOp::Commit(text))
}
