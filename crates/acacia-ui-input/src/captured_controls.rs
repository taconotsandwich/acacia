//! Hides the keys and mouse buttons a rebind captured from the UI.
//!
//! A rebind takes its press out of the actions `Input` resolves, but the UI
//! reads a window's keys, text and buttons from the window feed, which still
//! has them.

use std::borrow::Cow;
use std::ops::RangeInclusive;

use acacia_input::ControlId;
use acacia_input::engine::InputState;
use acacia_input::ui_bridge::UICapturedControls;
use acacia_input_core::window_feed::{
    FeedKeyModifiers, FeedPointer, FeedPointerButton, FeedPointerKind, FeedPointerSample, FeedTextEvent,
    WindowFeedFrame,
};

/// The mouse buttons a rebind can capture: the button, its control and its
/// bit in a sample's button mask.
const BUTTONS: [(FeedPointerButton, &str, u8); 5] = [
    (FeedPointerButton::Left, "Mouse/LeftButton", 0x01),
    (FeedPointerButton::Right, "Mouse/RightButton", 0x02),
    (FeedPointerButton::Middle, "Mouse/MiddleButton", 0x04),
    (FeedPointerButton::Back, "Mouse/Button4", 0x08),
    (FeedPointerButton::Forward, "Mouse/Button5", 0x10),
];

/// A modifier's two keys, each hiding the modifier only while the other is up.
type ModifierKeys = (&'static str, &'static str, fn(&mut FeedKeyModifiers) -> &mut bool);

const MODIFIERS: [ModifierKeys; 4] = [
    ("Keyboard/ControlLeft", "Keyboard/ControlRight", |held| {
        &mut held.control
    }),
    ("Keyboard/ShiftLeft", "Keyboard/ShiftRight", |held| &mut held.shift),
    ("Keyboard/AltLeft", "Keyboard/AltRight", |held| &mut held.alt),
    ("Keyboard/MetaLeft", "Keyboard/MetaRight", |held| &mut held.meta),
];

/// `win` without what a rebind captured: from the captured press to its
/// release, its edges, repeats and text are gone, and it is held nowhere.
pub(crate) fn without_captured_controls<'a>(
    win: &'a WindowFeedFrame,
    captured: &UICapturedControls,
    input: &InputState,
) -> Cow<'a, WindowFeedFrame> {
    if captured.held.is_empty() && captured.pressed.is_empty() {
        return Cow::Borrowed(win);
    }
    let mut win = win.clone();
    hide_modifiers(&mut win, captured, input);
    hide_keys(&mut win, captured);
    for pointer in &mut win.pointers {
        if pointer.kind == FeedPointerKind::Mouse {
            hide_buttons(pointer, captured);
        }
    }
    Cow::Owned(win)
}

/// The stretches of the frame over which `control` is hidden, as ranges of
/// its edges' sequence. `edges` are its presses and releases in order. A
/// stretch without a release runs past the frame.
fn hidden_spans(
    control: &str,
    captured: &UICapturedControls,
    edges: impl Iterator<Item = (usize, bool)>,
) -> Vec<RangeInclusive<usize>> {
    let mut spans = Vec::new();
    let mut open = captured.held.contains(control).then_some(0);
    let mut capturing = captured.pressed.contains(control);
    for (sequence, pressed) in edges {
        match open {
            None if pressed && capturing => {
                capturing = false;
                open = Some(sequence);
            }
            Some(start) if !pressed => {
                spans.push(start..=sequence);
                open = None;
            }
            _ => {}
        }
    }
    spans.extend(open.map(|start| start..=usize::MAX));
    spans
}

fn hides(spans: &[RangeInclusive<usize>], sequence: usize) -> bool {
    spans.iter().any(|span| span.contains(&sequence))
}

fn key_spans(win: &WindowFeedFrame, control: &str, captured: &UICapturedControls) -> Vec<RangeInclusive<usize>> {
    let edges = win.key_transitions.iter().filter(|edge| edge.control_path == control);
    hidden_spans(control, captured, edges.map(|edge| (edge.key_sequence, edge.pressed)))
}

/// Clears the modifiers a captured key held down. The feed says that a
/// modifier is held, not by which key, so what `input` reads of the other key
/// decides whether the modifier stays. `keyboard_modifiers` are those of the
/// last ordinary key pressed.
fn hide_modifiers(win: &mut WindowFeedFrame, captured: &UICapturedControls, input: &InputState) {
    let held = |path: &str| {
        let control = input.interner.lookup(path);
        control.is_some_and(|control| input.raw_state.keyboard.is_held(ControlId(control)))
    };
    let ordinary = |path: &str| !MODIFIERS.iter().any(|(left, right, _)| [*left, *right].contains(&path));
    let last_press = win
        .key_transitions
        .iter()
        .rfind(|edge| edge.pressed && ordinary(&edge.control_path))
        .map_or(usize::MAX, |edge| edge.key_sequence);
    for (left, right, modifier) in MODIFIERS {
        for (key, other) in [(left, right), (right, left)] {
            let spans = key_spans(win, key, captured);
            if spans.is_empty() || held(other) && !hides(&key_spans(win, other, captured), usize::MAX) {
                continue;
            }
            for press in &mut win.key_presses {
                *modifier(&mut press.modifiers) &= !hides(&spans, press.key_sequence);
            }
            for edge in &mut win.key_transitions {
                *modifier(&mut edge.modifiers) &= !hides(&spans, edge.key_sequence);
            }
            *modifier(&mut win.keyboard_modifiers) &= !hides(&spans, last_press);
            *modifier(&mut win.current_modifiers) &= !hides(&spans, usize::MAX);
        }
    }
}

/// Drops the captured keys' presses, repeats and releases, and the text the
/// presses typed.
fn hide_keys(win: &mut WindowFeedFrame, captured: &UICapturedControls) {
    let hidden: Vec<_> = captured
        .held
        .union(&captured.pressed)
        .filter(|control| control.starts_with("Keyboard/"))
        .map(|control| (control, key_spans(win, control, captured)))
        .collect();
    let is_hidden = |control: &String, sequence: usize| {
        hidden
            .iter()
            .any(|(path, spans)| *path == control && hides(spans, sequence))
    };

    let mut keys: Vec<_> = win
        .key_presses
        .iter()
        .map(|press| {
            let typed = is_hidden(&press.control_path, press.key_sequence);
            (press.key_sequence, press.text_before, typed)
        })
        .chain(
            win.key_transitions
                .iter()
                .filter(|edge| !edge.pressed)
                .map(|edge| (edge.key_sequence, edge.text_before, false)),
        )
        .collect();
    keys.sort_unstable();
    // A key's text arrives just before its press.
    let mut typed = vec![false; win.text_events.len()];
    let mut taken = 0;
    for (_, text_before, hidden) in keys {
        if hidden
            && text_before > taken
            && let Some(own) = typed.get_mut(text_before - 1)
        {
            *own = matches!(win.text_events[text_before - 1], FeedTextEvent::KeyText(_));
        }
        taken = text_before;
    }

    win.key_presses
        .retain(|press| !is_hidden(&press.control_path, press.key_sequence));
    win.key_transitions
        .retain(|edge| !is_hidden(&edge.control_path, edge.key_sequence));
    if !typed.contains(&true) {
        return;
    }
    let kept = |before: usize| typed[..before.min(typed.len())].iter().filter(|gone| !**gone).count();
    for press in &mut win.key_presses {
        press.text_before = kept(press.text_before);
    }
    for edge in &mut win.key_transitions {
        edge.text_before = kept(edge.text_before);
    }
    let mut gone = typed.iter();
    win.text_events.retain(|_| !gone.next().is_some_and(|gone| *gone));
    let mut gone = typed.iter();
    win.text_pointer_sequences
        .retain(|_| !gone.next().is_some_and(|gone| *gone));
}

/// Drops the captured buttons' edges and lifts them from every sample they
/// were held in. The pointer goes on moving as it did.
fn hide_buttons(pointer: &mut FeedPointer, captured: &UICapturedControls) {
    for (button, control, bit) in BUTTONS {
        let edges = pointer.transitions.iter().filter(|edge| edge.button == button);
        let spans = hidden_spans(control, captured, edges.map(|edge| (edge.sequence, edge.pressed)));
        if spans.is_empty() {
            continue;
        }
        if captured.held.contains(control) {
            lift(&mut pointer.frame_start, bit);
        }
        if hides(&spans, usize::MAX) {
            lift(&mut pointer.sample, bit);
        }
        pointer
            .transitions
            .retain(|edge| edge.button != button || !hides(&spans, edge.sequence));
        for edge in &mut pointer.transitions {
            if hides(&spans, edge.sequence) {
                lift(&mut edge.sample, bit);
            }
        }
    }
}

/// Lets `bit`'s button up in `sample`. A mouse presses as hard as its buttons
/// are held, so one that holds nothing else presses nothing.
fn lift(sample: &mut FeedPointerSample, bit: u8) {
    sample.buttons_mask &= !bit;
    if sample.buttons_mask == 0 {
        sample.pressure = 0.0;
    }
}
