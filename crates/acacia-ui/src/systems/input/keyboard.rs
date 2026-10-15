use super::{
    frame::{KeyPress, KeyboardFrame},
    ClipboardIntent,
};
use acacia_ui_api::{UiActionModifiers, UiFocusDirection};
use acacia_ui_controls::StepOp;
use acacia_ui_text::{HistoryStep, TextEditKeys};
use acacia_window::{WindowId, WindowInputFrame, WindowInputFrames};

/// The keys a chord names as modifiers rather than as the key itself.
const CHORD_MODIFIERS: [&str; 8] = [
    "LeftShift",
    "RightShift",
    "LeftCtrl",
    "RightCtrl",
    "LeftAlt",
    "RightAlt",
    "LeftSuper",
    "RightSuper",
];

/// Read only the keys and text delivered to this window.
pub(super) fn read_keyboard_frame(
    world: &acacia_ecs::World,
    window: WindowId,
) -> Option<KeyboardFrame> {
    let frames = world.get_resource::<WindowInputFrames>()?;
    Some(from_window(frames.get(window)?, cfg!(target_os = "macos")))
}

fn from_window(input: &WindowInputFrame, macos: bool) -> KeyboardFrame {
    let chords = chord_keys(input);
    let key_down = |path: &str| {
        chords
            .iter()
            .any(|press| Some(press.key.as_str()) == path.strip_prefix("Keyboard/"))
    };
    let modifiers = modifiers(input);
    let key_modifiers = |key: &str| {
        chords
            .iter()
            .find(|press| press.key == key)
            .map_or(modifiers, |press| press.modifiers)
    };
    let accelerator_modifier = if macos {
        UiActionModifiers::META
    } else {
        UiActionModifiers::CONTROL
    };
    let accelerator = |key: &str| key_modifiers(key).contains(accelerator_modifier);
    let editing_modifiers = chords
        .iter()
        .find(|press| {
            matches!(
                press.key.as_str(),
                "Backspace"
                    | "Delete"
                    | "ArrowLeft"
                    | "ArrowRight"
                    | "ArrowUp"
                    | "ArrowDown"
                    | "Home"
                    | "End"
            )
        })
        .map_or(modifiers, |press| press.modifiers);
    let word = editing_modifiers.contains(if macos {
        UiActionModifiers::ALT
    } else {
        UiActionModifiers::CONTROL
    });
    let keyboard = KeyboardFrame {
        modifiers,
        select_all: accelerator("A") && key_down("Keyboard/A"),
        // Native text-editing facts, reused from the shared keyboard
        // routing: committed printable text plus the edit keys that fired
        // this frame.
        text_events: input.text_events().to_vec(),
        composition: input.composition().clone(),
        edit_keys: TextEditKeys {
            backspace: key_down("Keyboard/Backspace"),
            delete: key_down("Keyboard/Delete"),
            left: key_down("Keyboard/ArrowLeft"),
            right: key_down("Keyboard/ArrowRight"),
            up: key_down("Keyboard/ArrowUp"),
            down: key_down("Keyboard/ArrowDown"),
            home: key_down("Keyboard/Home"),
            end: key_down("Keyboard/End"),
            // Held shift turns navigation into selection rather than firing an
            // edit of its own.
            extend: editing_modifiers.contains(UiActionModifiers::SHIFT),
            word,
        },
        clipboard: match () {
            _ if accelerator("C") && key_down("Keyboard/C") => Some(ClipboardIntent::Copy),
            _ if accelerator("X") && key_down("Keyboard/X") => Some(ClipboardIntent::Cut),
            _ if accelerator("V") && key_down("Keyboard/V") => Some(ClipboardIntent::Paste),
            _ => None,
        },
        // Shifted Z and Y both step forward, because both are what people who
        // learned this on different platforms reach for.
        history: match () {
            _ if accelerator("Y") && key_down("Keyboard/Y") => Some(HistoryStep::Forward),
            _ if !accelerator("Z") || !key_down("Keyboard/Z") => None,
            _ if key_modifiers("Z").contains(UiActionModifiers::SHIFT) => {
                Some(HistoryStep::Forward)
            }
            _ => Some(HistoryStep::Back),
        },
        // Slider stepping shares the arrow/home/end keys with text editing;
        // they route by focused control kind, so at most one consumer acts per
        // frame.
        slider_step: if key_down("Keyboard/ArrowUp") || key_down("Keyboard/ArrowRight") {
            Some(StepOp::Increment)
        } else if key_down("Keyboard/ArrowDown") || key_down("Keyboard/ArrowLeft") {
            Some(StepOp::Decrement)
        } else if key_down("Keyboard/PageUp") {
            Some(StepOp::PageIncrement)
        } else if key_down("Keyboard/PageDown") {
            Some(StepOp::PageDecrement)
        } else if key_down("Keyboard/Home") {
            Some(StepOp::Home)
        } else if key_down("Keyboard/End") {
            Some(StepOp::End)
        } else {
            None
        },
        // Tab is nobody else's key, so it always asks focus to move. The
        // arrows are shared with text editing and slider stepping, so they ask
        // here and the router decides -- at most one consumer acts per frame.
        navigation: if key_down("Keyboard/Tab") {
            Some(if key_modifiers("Tab").contains(UiActionModifiers::SHIFT) {
                UiFocusDirection::Previous
            } else {
                UiFocusDirection::Next
            })
        } else if key_down("Keyboard/ArrowLeft") {
            Some(UiFocusDirection::Left)
        } else if key_down("Keyboard/ArrowRight") {
            Some(UiFocusDirection::Right)
        } else if key_down("Keyboard/ArrowUp") {
            Some(UiFocusDirection::Up)
        } else if key_down("Keyboard/ArrowDown") {
            Some(UiFocusDirection::Down)
        } else {
            None
        },
        chords,
    };
    keyboard
}

/// The name of every key that went down this frame, apart from the modifiers a
/// chord names separately.
///
/// Authored chords match the control names the backend reported to this
/// window; names are independent of the gameplay control-path interner.
fn chord_keys(input: &WindowInputFrame) -> Vec<KeyPress> {
    let mut held = CHORD_MODIFIERS.map(|name| input.is_key_held(&format!("Keyboard/{name}")));
    let modifier_index = |path: &str| {
        CHORD_MODIFIERS
            .iter()
            .position(|name| Some(*name) == path.strip_prefix("Keyboard/"))
    };
    // Rewind the final held state, then replay edges to retain each chord's
    // own modifiers even when the whole chord arrived between two frames.
    for edge in input.key_transitions().iter().rev() {
        if let Some(index) = modifier_index(&edge.control_path) {
            held[index] = !edge.pressed;
        }
    }
    let mut keys = Vec::new();
    for edge in input.key_transitions() {
        if let Some(index) = modifier_index(&edge.control_path) {
            held[index] = edge.pressed;
        } else if edge.pressed {
            if let Some(key) = edge.control_path.strip_prefix("Keyboard/") {
                let mut modifiers = UiActionModifiers::EMPTY;
                for (pair, bit) in held.chunks_exact(2).zip([
                    UiActionModifiers::SHIFT,
                    UiActionModifiers::CONTROL,
                    UiActionModifiers::ALT,
                    UiActionModifiers::META,
                ]) {
                    if pair[0] || pair[1] {
                        modifiers = modifiers.with(bit);
                    }
                }
                keys.push(KeyPress {
                    key: key.to_owned(),
                    modifiers,
                });
            }
        }
    }
    keys
}

pub(super) fn modifiers(input: &WindowInputFrame) -> UiActionModifiers {
    let mut modifiers = UiActionModifiers::EMPTY;
    for (left, right, bit) in [
        (
            "Keyboard/LeftShift",
            "Keyboard/RightShift",
            UiActionModifiers::SHIFT,
        ),
        (
            "Keyboard/LeftCtrl",
            "Keyboard/RightCtrl",
            UiActionModifiers::CONTROL,
        ),
        (
            "Keyboard/LeftAlt",
            "Keyboard/RightAlt",
            UiActionModifiers::ALT,
        ),
        (
            "Keyboard/LeftSuper",
            "Keyboard/RightSuper",
            UiActionModifiers::META,
        ),
    ] {
        if input.is_key_held(left) || input.is_key_held(right) {
            modifiers = modifiers.with(bit);
        }
    }
    modifiers
}

#[cfg(test)]
#[path = "../../tests/systems/input/keyboard/mod.rs"]
mod tests;
