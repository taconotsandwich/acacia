//! Keys that stand for a command.
//!
//! An element writes `aria-keyshortcuts` beside the `command` it already
//! names, and any chord it names then means what pressing it means. Nothing
//! about the element changes: the same semantic command is published, by the
//! same act, so a consumer that subscribed to the command hears the keys
//! without knowing there were any.
//!
//! An attribute value is one or more whitespace-separated ARIA chords, such
//! as `Control+Shift+S` or `Control+S Meta+S`. Each chord names ARIA modifiers
//! (`Control`, `Shift`, `Alt`, `Meta`) and one key token matched against the
//! device's physical code (`S` -> `KeyS`, `1` -> `Digit1`, `/` -> `Slash`, or
//! named keys like `Escape`, `Delete`, `ArrowRight`, `F2`). Nothing is guessed
//! at: a chord that names a modifier this build does not have, or a key no
//! device reports, matches nothing rather than matching something near it. The
//! modifiers must match exactly too, so `Control+S` is not what
//! `Control+Shift+S` presses.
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

use super::*;

/// The chord list an element answers to.
const SHORTCUT: &str = "aria-keyshortcuts";

/// One authored chord: what must be held with it, and the key it names.
pub(crate) struct Chord<'a> {
    /// Modifiers the chord names, which must be exactly those held.
    modifiers: UiActionModifiers,
    /// The ARIA key token matched against the device's physical key code.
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
    store: &UIDocumentStore,
    screens: Option<&acacia_ui_mount::screen_flow::UIScreenStack>,
    canvases: &[acacia_core::Entity],
    keyboard: &UiInputKeyStep,
    suppress_escape: bool,
) -> Option<(acacia_core::Entity, u32, UiActionModifiers)> {
    canvases.iter().copied().find_map(|entity| {
        let state = store
            .get(entity)
            .filter(|_| !focus::settle::covered_with_screens(store, screens, entity))?;
        let (node, modifiers) = commanded(state, keyboard, suppress_escape)?;
        Some((entity, node, modifiers))
    })
}

/// The element on `state` whose chord the keys just made, and the modifiers
/// of the matching chord, when one has it.
fn commanded(
    state: &MountedUIInstance,
    keyboard: &UiInputKeyStep,
    suppress_escape: bool,
) -> Option<(u32, UiActionModifiers)> {
    if keyboard.pressed_keys.is_empty() || answered_by_focus(state, keyboard) {
        return None;
    }
    let view = state.view();
    // A modal scope owns the keys for as long as it is up, so a chord outside
    // one is as unreachable as the focus it cannot take.
    let scope = focus::active_trap(view).unwrap_or(view.root());
    let mut best: Option<((u8, usize), u32, UiActionModifiers)> = None;
    let mut stack = vec![scope];
    while let Some(node) = stack.pop() {
        stack.extend(view.children(node).iter().rev().copied());
        let Some(modifiers) = matching_modifiers(view, node, keyboard, suppress_escape) else {
            continue;
        };
        let ranked = (rank(view, state.focused_node, node), node, modifiers);
        if best.is_none_or(|(current, _, _)| ranked.0 < current) {
            best = Some(ranked);
        }
    }
    best.map(|(_, node, modifiers)| (node, modifiers))
}

/// Whether the element focus is on answered this frame's keys itself.
///
/// The keys reach one place at a time. A field being typed into has them, and
/// so does a slider being stepped, so what they did there is not also a
/// command -- which is what lets a bare letter be a shortcut at all.
fn answered_by_focus(state: &MountedUIInstance, keyboard: &UiInputKeyStep) -> bool {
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
                || keyboard.submit
                || (keyboard.cancel && !state.is_disabled(focused))
        }
        Some(ControlKind::Slider | ControlKind::Radio | ControlKind::SplitView | ControlKind::Tab) => {
            keyboard.step.is_some()
        }
        _ => false,
    }
}

/// The modifiers of the first chord `node` names that matches the keys just
/// pressed, if `node` is shown, enabled, and carries a matching chord.
fn matching_modifiers(
    view: MountedDom<'_>,
    node: u32,
    keyboard: &UiInputKeyStep,
    suppress_escape: bool,
) -> Option<UiActionModifiers> {
    let raw = view.value(node, SHORTCUT)?;
    if !there(view, node) {
        return None;
    }
    raw.split_ascii_whitespace()
        .filter_map(parse)
        .filter(|chord| {
            !(suppress_escape
                && chord.modifiers == UiActionModifiers::EMPTY
                && chord.key.eq_ignore_ascii_case("Escape"))
        })
        .find_map(|chord| {
            keyboard
                .pressed_keys
                .iter()
                .any(|down| down.modifiers == chord.modifiers && matches_physical_key(&down.key, chord.key))
                .then_some(chord.modifiers)
        })
}

/// Whether `node` is somewhere a press could have reached at all: shown, and
/// not inside a control that is turned off.
fn there(view: MountedDom<'_>, node: u32) -> bool {
    focus::shown(view, node) && !is_within_disabled_control(view, node)
}

/// How far `node` is from focus. An element focus sits inside is nearer than
/// one it does not, and the innermost of those is nearest of all; everything
/// else ties and keeps document order via strict `<` selection.
fn rank(view: MountedDom<'_>, focused: Option<u32>, node: u32) -> (u8, usize) {
    match focused.and_then(|from| hops(view, from, node)) {
        Some(hops) => (0, hops),
        None => (1, 0),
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

const PUNCTUATION_CODES: &[(u8, &str)] = &[
    (b'/', "Slash"),
    (b'-', "Minus"),
    (b'=', "Equal"),
    (b'[', "BracketLeft"),
    (b']', "BracketRight"),
    (b'\\', "Backslash"),
    (b';', "Semicolon"),
    (b'\'', "Quote"),
    (b',', "Comma"),
    (b'.', "Period"),
    (b'`', "Backquote"),
];

/// Whether the ARIA key `token` matches physical key name `device_key`.
fn matches_physical_key(device_key: &str, token: &str) -> bool {
    if token.len() == 1 {
        let ch = token.as_bytes()[0];
        if ch.is_ascii_alphabetic() {
            return matches_prefixed_char(device_key, "Key", ch);
        }
        if ch.is_ascii_digit() {
            return matches_prefixed_char(device_key, "Digit", ch);
        }
        return PUNCTUATION_CODES
            .iter()
            .find(|(byte, _)| *byte == ch)
            .is_some_and(|(_, code)| device_key.eq_ignore_ascii_case(code));
    }
    device_key.eq_ignore_ascii_case(token)
}

fn matches_prefixed_char(device_key: &str, prefix: &str, ch: u8) -> bool {
    device_key.len() == prefix.len() + 1
        && device_key[..prefix.len()].eq_ignore_ascii_case(prefix)
        && device_key.as_bytes()[prefix.len()].eq_ignore_ascii_case(&ch)
}

/// The chord `spec` names, or nothing where it names no chord at all: no key,
/// two keys, or a word that is neither an ARIA modifier nor a key.
pub(crate) fn parse(spec: &str) -> Option<Chord<'_>> {
    let mut modifiers = UiActionModifiers::EMPTY;
    let mut key: Option<&str> = None;
    for token in spec.split('+') {
        let token = token.trim();
        match token {
            "Shift" => modifiers = modifiers.with(UiActionModifiers::SHIFT),
            "Control" => modifiers = modifiers.with(UiActionModifiers::CONTROL),
            "Alt" => modifiers = modifiers.with(UiActionModifiers::ALT),
            "Meta" => modifiers = modifiers.with(UiActionModifiers::META),
            "" => return None,
            _ if key.is_some() => return None,
            _ => key = Some(token),
        }
    }
    Some(Chord { modifiers, key: key? })
}
