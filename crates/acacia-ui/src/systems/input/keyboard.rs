use super::{
    frame::{KeyPress, KeyboardFrame},
    ClipboardIntent,
};
use acacia_ui_api::{UiActionModifiers, UiFocusDirection};
use acacia_ui_controls::StepOp;
use acacia_ui_text::{HistoryStep, TextEditKeys};
use acacia_window::{
    WindowId, WindowInputFrame, WindowInputFrames, WindowKeyModifiers, WindowTextEvent,
};

/// A focused element can reserve whitespace-separated device key names with
/// `key-claims`, or `*` for every key, regardless of modifiers. The consumer
/// reads the unchanged window input; default UI key handling must not also act.
pub(super) fn claimed_by_focus(
    store: &super::UiDocumentStore,
    canvases: &[acacia_core::Entity],
    keyboard: &KeyboardFrame,
) -> bool {
    let Some(state) =
        super::navigate::answering_canvas(store, canvases).and_then(|canvas| store.get(canvas))
    else {
        return false;
    };
    let view = state.view();
    state.focused_node.is_some_and(|focused| {
        super::focus::is_focusable(view, focused)
            && view.value(focused, "key-claims").is_some_and(|claims| {
                claims.split_ascii_whitespace().any(|name| {
                    name == "*"
                        || keyboard
                            .chords
                            .iter()
                            .any(|press| press.key.eq_ignore_ascii_case(name))
                })
            })
    })
}

/// The keys a chord names as modifiers rather than as the key itself.
const CHORD_MODIFIERS: [&str; 8] = [
    "ShiftLeft",
    "ShiftRight",
    "ControlLeft",
    "ControlRight",
    "AltLeft",
    "AltRight",
    "MetaLeft",
    "MetaRight",
];

/// Read the keys and text delivered to this window, as the steps they route
/// in: one for each key that went down, in arrival order, carrying the text
/// that arrived since the key before it, then one for the text that arrived
/// after the last key. Text a pointer-button edge came between it and its key
/// is a step of its own. A frame with neither is still one step.
pub(super) fn read_keyboard_frames(
    world: &acacia_ecs::World,
    window: WindowId,
) -> Option<Vec<KeyboardFrame>> {
    let frames = world.get_resource::<WindowInputFrames>()?;
    Some(from_window(frames.get(window)?, cfg!(target_os = "macos")))
}

/// A press is one step of its own, so ten presses of a key are ten edits and
/// a key pressed between two runs of text acts between them. The backend
/// reports a key's own text just before the key, so that text is the step's.
fn from_window(input: &WindowInputFrame, macos: bool) -> Vec<KeyboardFrame> {
    let text = input.text_events();
    let marks = input.text_pointer_sequences();
    let mut steps = Vec::new();
    let mut taken = 0;
    for press in input.key_presses() {
        let Some(key) = press.control_path.strip_prefix("Keyboard/") else {
            continue;
        };
        if CHORD_MODIFIERS.contains(&key) {
            continue;
        }
        let arrived = press.text_before.clamp(taken, text.len());
        let mark = press.pointer_sequence;
        let own = taken + marks[taken..arrived].partition_point(|&sequence| sequence < mark);
        text_steps(input, taken..own, macos, &mut steps);
        steps.push(step(
            input,
            Some(key),
            &text[own..arrived],
            press.modifiers,
            mark,
            macos,
        ));
        taken = arrived;
    }
    text_steps(input, taken..text.len(), macos, &mut steps);
    if steps.is_empty() {
        steps.push(step(
            input,
            None,
            &[],
            input.keyboard_modifiers(),
            usize::MAX,
            macos,
        ));
    }
    steps
}

/// The text events in `range`, as one step for each run of them no
/// pointer-button edge came between.
fn text_steps(
    input: &WindowInputFrame,
    range: std::ops::Range<usize>,
    macos: bool,
    steps: &mut Vec<KeyboardFrame>,
) {
    let text = &input.text_events()[range.clone()];
    let marks = &input.text_pointer_sequences()[range];
    let mut start = 0;
    for run in marks.chunk_by(|a, b| a == b) {
        let end = start + run.len();
        steps.push(step(
            input,
            None,
            &text[start..end],
            input.keyboard_modifiers(),
            run[0],
            macos,
        ));
        start = end;
    }
}

/// One step: the text that arrived before `key`, then `key` itself, by the
/// name the device gives it, with the modifiers it went down with, after the
/// pointer-button edges numbered below `pointer_sequence`.
fn step(
    input: &WindowInputFrame,
    key: Option<&str>,
    text: &[WindowTextEvent],
    facts: WindowKeyModifiers,
    pointer_sequence: usize,
    macos: bool,
) -> KeyboardFrame {
    let key_down = |name: &str| key == Some(name);
    let accelerated = if macos { facts.meta } else { facts.control };
    let accelerator = |name: &str| accelerated && key_down(name);
    let word = if macos { facts.alt } else { facts.control };
    KeyboardFrame {
        pointer_sequence,
        modifiers: action_modifiers(facts),
        select_all: accelerator("KeyA"),
        // Native text-editing facts, reused from the shared keyboard
        // routing: committed printable text plus the edit key that fired.
        text_events: text.to_vec(),
        composition: input.composition().clone(),
        edit_keys: TextEditKeys {
            backspace: key_down("Backspace"),
            delete: key_down("Delete"),
            left: key_down("ArrowLeft"),
            right: key_down("ArrowRight"),
            up: key_down("ArrowUp"),
            down: key_down("ArrowDown"),
            home: key_down("Home"),
            end: key_down("End"),
            // Held shift turns navigation into selection rather than firing an
            // edit of its own.
            extend: facts.shift,
            word,
        },
        clipboard: match () {
            _ if accelerator("KeyC") => Some(ClipboardIntent::Copy),
            _ if accelerator("KeyX") => Some(ClipboardIntent::Cut),
            _ if accelerator("KeyV") => Some(ClipboardIntent::Paste),
            _ => None,
        },
        // Shifted Z and Y both step forward, because both are what people who
        // learned this on different platforms reach for.
        history: match () {
            _ if accelerator("KeyY") => Some(HistoryStep::Forward),
            _ if !accelerator("KeyZ") => None,
            _ if facts.shift => Some(HistoryStep::Forward),
            _ => Some(HistoryStep::Back),
        },
        // Slider stepping shares the arrow/home/end keys with text editing;
        // they route by focused control kind, so at most one consumer acts on
        // a press.
        slider_step: match key {
            Some("ArrowUp" | "ArrowRight") => Some(StepOp::Increment),
            Some("ArrowDown" | "ArrowLeft") => Some(StepOp::Decrement),
            Some("PageUp") => Some(StepOp::PageIncrement),
            Some("PageDown") => Some(StepOp::PageDecrement),
            Some("Home") => Some(StepOp::Home),
            Some("End") => Some(StepOp::End),
            _ => None,
        },
        // Tab and arrows request navigation. The router first respects the
        // focused element's key claims and native controls' editing keys.
        navigation: match key {
            Some("Tab") if facts.shift => Some(UiFocusDirection::Previous),
            Some("Tab") => Some(UiFocusDirection::Next),
            Some("ArrowLeft") => Some(UiFocusDirection::Left),
            Some("ArrowRight") => Some(UiFocusDirection::Right),
            Some("ArrowUp") => Some(UiFocusDirection::Up),
            Some("ArrowDown") => Some(UiFocusDirection::Down),
            _ => None,
        },
        // Authored chords match the control names the backend reported to
        // this window; names are independent of the gameplay control-path
        // interner. The press keeps the modifiers it went down with.
        chords: key
            .map(|key| KeyPress {
                key: key.to_owned(),
                modifiers: action_modifiers(facts),
            })
            .into_iter()
            .collect(),
    }
}

pub(super) fn modifiers(input: &WindowInputFrame) -> UiActionModifiers {
    action_modifiers(input.modifiers())
}

fn action_modifiers(facts: acacia_window::WindowKeyModifiers) -> UiActionModifiers {
    let mut modifiers = UiActionModifiers::EMPTY;
    for (active, bit) in [
        (facts.shift, UiActionModifiers::SHIFT),
        (facts.control, UiActionModifiers::CONTROL),
        (facts.alt, UiActionModifiers::ALT),
        (facts.meta, UiActionModifiers::META),
    ] {
        if active {
            modifiers = modifiers.with(bit);
        }
    }
    modifiers
}

#[cfg(test)]
#[path = "../../tests/systems/input/keyboard/mod.rs"]
mod tests;
