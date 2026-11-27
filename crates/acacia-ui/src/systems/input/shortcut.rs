//! Keys that stand for a command.
//!
//! An element writes `data-shortcut` beside the `data-action` it already
//! names, and the chord it names then means what pressing it means. Nothing
//! about the element changes: the same semantic command is published, by the
//! same act, so a consumer that subscribed to the command hears the keys
//! without knowing there were any.
//!
//! A chord is the modifiers held with it and the one key it names, written
//! `ctrl+shift+KeyS`. The key is the name the device gives it -- `KeyS`, `F2`,
//! `Escape`, `Digit1` -- matched without regard to case, and the modifiers are
//! `ctrl`, `shift`, `alt` and `meta`. Nothing is guessed at: a chord that names a
//! modifier this build does not have, or a key no device reports, matches
//! nothing rather than matching something near it. The modifiers must match
//! exactly too, so `ctrl+KeyS` is not what `ctrl+shift+KeyS` presses.
//!
//! Three things decide which of several chords a press means, in this order.
//! A modal scope that is up owns the keys, exactly as it owns focus. Then the
//! element focus is on is asked first: a chord it answered this frame -- text
//! it took, an edit key it acted on, a step a slider made -- is that element's
//! and not a command as well. What is left is ranked by focus: a chord written
//! on the focused element, or on something it sits inside, beats one written
//! further away, and the first written wins among equals. One press means one
//! command, so the canvas nearest the front that has one answers for the
//! window.

use acacia_ui_api::UiActionModifiers;

use super::frame::KeyboardFrame;
use super::*;

/// The chord an element answers to.
const SHORTCUT: &str = "data-shortcut";

/// One authored chord: what must be held with it, and the key it names.
struct Chord<'a> {
    /// Modifiers the chord names, which must be exactly those held.
    modifiers: UiActionModifiers,
    /// The device's name for the key itself.
    key: &'a str,
}

/// The canvas that answers this window's chord, and the element on it whose
/// command the keys just asked for.
///
/// One press means one command, so the search stops at the first canvas that
/// has one -- and routing visits canvases from the front, which is the one
/// nearest whoever pressed the keys. A canvas a host's modal scope covers has
/// none: the scope owns the keys.
pub(super) fn answering_canvas(
    store: &UiDocumentStore,
    canvases: &[acacia_core::Entity],
    keyboard: &KeyboardFrame,
) -> Option<(acacia_core::Entity, u32, UiActionModifiers)> {
    canvases.iter().copied().find_map(|entity| {
        let state = store
            .get(entity)
            .filter(|_| !focus::settle::covered(store, entity))?;
        let node = commanded(state, keyboard)?;
        let chord = state.view().value(node, SHORTCUT).and_then(parse)?;
        Some((entity, node, chord.modifiers))
    })
}

/// The element on `state` whose chord the keys just made, when one has it.
fn commanded(state: &MountedUiInstance, keyboard: &KeyboardFrame) -> Option<u32> {
    if keyboard.chords.is_empty() || answered_by_focus(state, keyboard) {
        return None;
    }
    let view = state.view();
    // A modal scope owns the keys for as long as it is up, so a chord outside
    // one is as unreachable as the focus it cannot take.
    let scope = focus::active_trap(view).unwrap_or(view.root());
    let mut best: Option<((u8, usize), u32)> = None;
    let mut written = 0usize;
    let mut stack = vec![scope];
    while let Some(node) = stack.pop() {
        stack.extend(view.children(node).iter().rev().copied());
        if !fires(view, node, keyboard) {
            continue;
        }
        let ranked = (rank(view, state.focused_node, node, written), node);
        written += 1;
        if best.is_none_or(|(current, _)| ranked.0 < current) {
            best = Some(ranked);
        }
    }
    best.map(|(_, node)| node)
}

/// Whether the element focus is on answered this frame's keys itself.
///
/// The keys reach one place at a time. A field being typed into has them, and
/// so does a slider being stepped, so what they did there is not also a
/// command -- which is what lets a bare letter be a shortcut at all.
fn answered_by_focus(state: &MountedUiInstance, keyboard: &KeyboardFrame) -> bool {
    let view = state.view();
    let Some(focused) = state.focused_node else {
        return false;
    };
    match control_kind(view, focused) {
        Some(ControlKind::TextInput) => {
            !keyboard.text_events.is_empty()
                || keyboard.select_all
                || keyboard.edit_keys.any()
                || keyboard.clipboard.is_some()
                || keyboard.history.is_some()
                || keyboard.chords.iter().any(|key| {
                    key.key.eq_ignore_ascii_case("Enter")
                        || (key.key.eq_ignore_ascii_case("Escape")
                            && controls::field_variant::is_search(view, focused))
                })
        }
        Some(
            ControlKind::Slider | ControlKind::Radio | ControlKind::SplitView | ControlKind::Tab,
        ) => keyboard.slider_step.is_some(),
        _ => false,
    }
}

/// Whether the chord `node` names is the one the keys just made.
fn fires(view: MountedDom<'_>, node: u32, keyboard: &KeyboardFrame) -> bool {
    let Some(chord) = view.value(node, SHORTCUT).and_then(parse) else {
        return false;
    };
    if !there(view, node) {
        return false;
    }
    keyboard
        .chords
        .iter()
        .any(|down| down.modifiers == chord.modifiers && down.key.eq_ignore_ascii_case(chord.key))
}

/// Whether `node` is somewhere a press could have reached at all: shown, and
/// not inside a control that is turned off.
fn there(view: MountedDom<'_>, node: u32) -> bool {
    focus::shown(view, node) && !is_within_disabled_control(view, node)
}

/// How far `node` is from focus. An element focus sits inside is nearer than
/// one it does not, and the innermost of those is nearest of all; everything
/// else is ranked by the order it was written in.
fn rank(view: MountedDom<'_>, focused: Option<u32>, node: u32, written: usize) -> (u8, usize) {
    match focused.and_then(|from| hops(view, from, node)) {
        Some(hops) => (0, hops),
        None => (1, written),
    }
}

/// How far above `from` `node` sits, when `node` is `from` or an ancestor of
/// it, and nothing when it is neither.
fn hops(view: MountedDom<'_>, from: u32, node: u32) -> Option<usize> {
    let mut current = Some(from);
    let mut hops = 0;
    while let Some(idx) = current {
        if idx == node {
            return Some(hops);
        }
        current = view.parent(idx);
        hops += 1;
    }
    None
}

/// The chord `spec` names, or nothing where it names no chord at all: no key,
/// two keys, or a word that is neither a modifier this build has nor a key.
fn parse(spec: &str) -> Option<Chord<'_>> {
    let mut modifiers = UiActionModifiers::EMPTY;
    let mut key: Option<&str> = None;
    for token in spec.split('+') {
        let token = token.trim();
        if token.eq_ignore_ascii_case("shift") {
            modifiers = modifiers.with(UiActionModifiers::SHIFT);
        } else if token.eq_ignore_ascii_case("ctrl") {
            modifiers = modifiers.with(UiActionModifiers::CONTROL);
        } else if token.eq_ignore_ascii_case("alt") {
            modifiers = modifiers.with(UiActionModifiers::ALT);
        } else if token.eq_ignore_ascii_case("meta") {
            modifiers = modifiers.with(UiActionModifiers::META);
        } else if token.is_empty() || key.is_some() {
            return None;
        } else {
            key = Some(token);
        }
    }
    Some(Chord {
        modifiers,
        key: key?,
    })
}
