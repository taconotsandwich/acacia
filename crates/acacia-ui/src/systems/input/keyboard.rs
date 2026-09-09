use super::{frame::KeyboardFrame, ClipboardIntent};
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
    let key_down = |path: &str| {
        input
            .key_transitions()
            .iter()
            .any(|edge| edge.pressed && edge.control_path == path)
    };
    let key_held = |path: &str| input.is_key_held(path);
    let either = |left: &str, right: &str| key_held(left) || key_held(right);
    let accelerator = if macos {
        either("Keyboard/LeftSuper", "Keyboard/RightSuper")
    } else {
        either("Keyboard/LeftCtrl", "Keyboard/RightCtrl")
    };
    let word = if macos {
        either("Keyboard/LeftAlt", "Keyboard/RightAlt")
    } else {
        either("Keyboard/LeftCtrl", "Keyboard/RightCtrl")
    };
    let modifiers = modifiers(input);
    let keyboard = KeyboardFrame {
        modifiers,
        select_all: accelerator && key_down("Keyboard/A"),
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
            extend: key_held("Keyboard/LeftShift") || key_held("Keyboard/RightShift"),
            word,
        },
        clipboard: match () {
            _ if !accelerator => None,
            _ if key_down("Keyboard/C") => Some(ClipboardIntent::Copy),
            _ if key_down("Keyboard/X") => Some(ClipboardIntent::Cut),
            _ if key_down("Keyboard/V") => Some(ClipboardIntent::Paste),
            _ => None,
        },
        // Shifted Z and Y both step forward, because both are what people who
        // learned this on different platforms reach for.
        history: match () {
            _ if !accelerator => None,
            _ if key_down("Keyboard/Y") => Some(HistoryStep::Forward),
            _ if !key_down("Keyboard/Z") => None,
            _ if key_held("Keyboard/LeftShift") || key_held("Keyboard/RightShift") => {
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
            Some(
                if key_held("Keyboard/LeftShift") || key_held("Keyboard/RightShift") {
                    UiFocusDirection::Previous
                } else {
                    UiFocusDirection::Next
                },
            )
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
        chords: chord_keys(&input),
    };
    keyboard
}

/// The name of every key that went down this frame, apart from the modifiers a
/// chord names separately.
///
/// Authored chords match the control names the backend reported to this
/// window; names are independent of the gameplay control-path interner.
fn chord_keys(input: &WindowInputFrame) -> Vec<String> {
    let mut keys: Vec<String> = input
        .key_transitions()
        .iter()
        .filter(|edge| edge.pressed)
        .map(|edge| edge.control_path.as_str())
        .filter_map(|path| path.strip_prefix("Keyboard/"))
        .filter(|name| !CHORD_MODIFIERS.contains(name))
        .map(str::to_owned)
        .collect();
    // A set has no order of its own, and what a frame reports must not depend
    // on one.
    keys.sort_unstable();
    keys.dedup();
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
mod tests {
    use super::*;
    use acacia_window::WindowEventKind;

    fn keys(names: &[&str], macos: bool) -> KeyboardFrame {
        let mut input = WindowInputFrame::new(WindowId(2));
        for name in names {
            input.ingest(&WindowEventKind::KeyboardInput {
                control_path: format!("Keyboard/{name}"),
                pressed: true,
            });
        }
        from_window(&input, macos)
    }

    #[test]
    fn platform_editing_accelerators_use_command_on_macos_and_control_elsewhere() {
        for (macos, accelerator, other) in [
            (true, "LeftSuper", "LeftCtrl"),
            (false, "LeftCtrl", "LeftSuper"),
        ] {
            for (key, intent) in [
                ("C", ClipboardIntent::Copy),
                ("X", ClipboardIntent::Cut),
                ("V", ClipboardIntent::Paste),
            ] {
                assert_eq!(keys(&[accelerator, key], macos).clipboard, Some(intent));
                assert_eq!(keys(&[other, key], macos).clipboard, None);
            }
            assert!(keys(&[accelerator, "A"], macos).select_all);
            assert!(!keys(&[other, "A"], macos).select_all);
            assert!(matches!(
                keys(&[accelerator, "Z"], macos).history,
                Some(HistoryStep::Back)
            ));
            assert!(matches!(
                keys(&[accelerator, "LeftShift", "Z"], macos).history,
                Some(HistoryStep::Forward)
            ));
            assert!(keys(&[other, "Z"], macos).history.is_none());
        }
    }

    #[test]
    fn word_navigation_uses_option_on_macos_and_control_elsewhere() {
        for (macos, modifier, other) in [
            (true, "LeftAlt", "LeftCtrl"),
            (false, "LeftCtrl", "LeftAlt"),
        ] {
            let frame = keys(&[modifier, "LeftShift", "ArrowLeft"], macos);
            assert!(frame.edit_keys.word && frame.edit_keys.extend && frame.edit_keys.left);
            assert!(!keys(&[other, "ArrowLeft"], macos).edit_keys.word);
        }
    }

    #[test]
    fn super_modifiers_preserve_meta_without_becoming_shortcut_keys() {
        for name in ["LeftSuper", "RightSuper"] {
            let frame = keys(&[name, "S"], false);
            assert!(frame.modifiers.contains(UiActionModifiers::META));
            assert!(!frame.modifiers.contains(UiActionModifiers::CONTROL));
            assert_eq!(frame.chords, ["S"]);
        }
    }
}
