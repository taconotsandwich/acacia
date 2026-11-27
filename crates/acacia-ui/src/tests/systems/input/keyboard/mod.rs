use super::*;
use acacia_ui_api::UiActionModifiers;
use acacia_window::WindowEventKind;

#[test]
fn released_chords_keep_their_modifiers_until_the_frame_is_consumed() {
    for (macos, modifier) in [(false, "ControlLeft"), (true, "MetaLeft")] {
        for key in ["KeyA", "KeyC", "KeyZ"] {
            let mut input = WindowInputFrame::new(WindowId(2));
            for (name, pressed) in [
                (modifier, true),
                (key, true),
                (key, false),
                (modifier, false),
            ] {
                input.ingest(&WindowEventKind::KeyboardInput {
                    control_path: format!("Keyboard/{name}"),
                    pressed,
                });
            }
            assert_eq!(input.keys_held().count(), 0);
            let frame = only_step(&input, macos);
            match key {
                "KeyA" => assert!(frame.select_all),
                "KeyC" => assert_eq!(frame.clipboard, Some(ClipboardIntent::Copy)),
                "KeyZ" => assert!(matches!(frame.history, Some(HistoryStep::Back))),
                _ => unreachable!(),
            }
            assert_eq!(
                action_modifiers(input.modifiers()),
                UiActionModifiers::EMPTY
            );
            input.begin_frame();
            let next = only_step(&input, macos);
            assert!(!next.select_all && next.clipboard.is_none() && next.history.is_none());
        }
    }
}

/// The one step a frame with at most one non-modifier press routes as.
fn only_step(input: &WindowInputFrame, macos: bool) -> KeyboardFrame {
    let mut steps = from_window(input, macos);
    assert_eq!(steps.len(), 1, "one press is one step");
    steps.remove(0)
}

fn key(name: &str, pressed: bool) -> WindowEventKind {
    WindowEventKind::KeyboardInput {
        control_path: format!("Keyboard/{name}"),
        pressed,
    }
}

fn keys(names: &[&str], macos: bool) -> KeyboardFrame {
    let mut input = WindowInputFrame::new(WindowId(2));
    for name in names {
        input.ingest(&key(name, true));
    }
    only_step(&input, macos)
}

#[test]
fn each_press_is_its_own_step_after_the_text_that_came_before_it() {
    let mut input = WindowInputFrame::new(WindowId(2));
    for event in [
        WindowEventKind::Text(acacia_window::WindowTextEvent::Committed("a".into())),
        key("KeyA", true),
        key("KeyA", false),
        key("ArrowLeft", true),
        key("ArrowLeft", false),
        key("ShiftLeft", true),
        key("ArrowLeft", true),
        WindowEventKind::Text(acacia_window::WindowTextEvent::Committed("b".into())),
    ] {
        input.ingest(&event);
    }
    let steps = from_window(&input, false);
    let read: Vec<_> = steps
        .iter()
        .map(|step| {
            (
                step.chords
                    .iter()
                    .map(|press| press.key.as_str())
                    .collect::<Vec<_>>(),
                step.text_events.len(),
                step.edit_keys.left,
            )
        })
        .collect();
    assert_eq!(
        read,
        vec![
            (vec!["KeyA"], 1, false),
            (vec!["ArrowLeft"], 0, true),
            (vec!["ArrowLeft"], 0, true),
            (Vec::new(), 1, false),
        ],
        "a key's own text comes before it, and text after the last key is a step of its own"
    );
    assert!(!steps[1].edit_keys.extend && steps[2].edit_keys.extend);
    assert_eq!(steps[2].modifiers, UiActionModifiers::SHIFT);
    assert_eq!(
        from_window(&WindowInputFrame::new(WindowId(2)), false).len(),
        1,
        "a frame with no keys and no text is still one step"
    );
}

#[test]
fn released_chords_keep_press_time_modifiers_without_claiming_later_plain_keys() {
    for (macos, modifier) in [(true, "MetaLeft"), (false, "ControlLeft")] {
        for letter in ["KeyA", "KeyC", "KeyX", "KeyV", "KeyZ"] {
            let mut input = WindowInputFrame::new(WindowId(2));
            for (name, pressed) in [
                (modifier, true),
                (letter, true),
                (letter, false),
                (modifier, false),
                (letter, true),
            ] {
                input.ingest(&key(name, pressed));
            }
            assert_eq!(
                action_modifiers(input.modifiers()),
                UiActionModifiers::EMPTY,
                "the modifier really is released now"
            );
            let steps = from_window(&input, macos);
            assert_eq!(steps.len(), 2, "each press is its own step");
            match letter {
                "KeyA" => assert!(steps[0].select_all),
                "KeyZ" => assert_eq!(steps[0].history, Some(HistoryStep::Back)),
                _ => assert!(steps[0].clipboard.is_some()),
            }
            let plain = &steps[1];
            assert!(!plain.select_all && plain.clipboard.is_none() && plain.history.is_none());
        }
    }
    let mut input = WindowInputFrame::new(WindowId(2));
    for (name, pressed) in [
        ("ShiftLeft", true),
        ("Tab", true),
        ("Tab", false),
        ("ShiftLeft", false),
    ] {
        input.ingest(&key(name, pressed));
    }
    assert_eq!(
        only_step(&input, true).navigation,
        Some(UiFocusDirection::Previous)
    );
}

#[test]
fn platform_editing_accelerators_use_command_on_macos_and_control_elsewhere() {
    for (macos, accelerator, other) in [
        (true, "MetaLeft", "ControlLeft"),
        (false, "ControlLeft", "MetaLeft"),
    ] {
        for (key, intent) in [
            ("KeyC", ClipboardIntent::Copy),
            ("KeyX", ClipboardIntent::Cut),
            ("KeyV", ClipboardIntent::Paste),
        ] {
            assert_eq!(keys(&[accelerator, key], macos).clipboard, Some(intent));
            assert_eq!(keys(&[other, key], macos).clipboard, None);
        }
        assert!(keys(&[accelerator, "KeyA"], macos).select_all);
        assert!(!keys(&[other, "KeyA"], macos).select_all);
        assert!(matches!(
            keys(&[accelerator, "KeyZ"], macos).history,
            Some(HistoryStep::Back)
        ));
        assert!(matches!(
            keys(&[accelerator, "ShiftLeft", "KeyZ"], macos).history,
            Some(HistoryStep::Forward)
        ));
        assert!(keys(&[other, "KeyZ"], macos).history.is_none());
    }
}

#[test]
fn word_navigation_uses_option_on_macos_and_control_elsewhere() {
    for (macos, modifier, other) in [
        (true, "AltLeft", "ControlLeft"),
        (false, "ControlLeft", "AltLeft"),
    ] {
        let frame = keys(&[modifier, "ShiftLeft", "ArrowLeft"], macos);
        assert!(frame.edit_keys.word && frame.edit_keys.extend && frame.edit_keys.left);
        assert!(!keys(&[other, "ArrowLeft"], macos).edit_keys.word);
    }
}

#[test]
fn super_modifiers_preserve_meta_without_becoming_shortcut_keys() {
    for name in ["MetaLeft", "MetaRight"] {
        let frame = keys(&[name, "KeyS"], false);
        assert!(frame.modifiers.contains(UiActionModifiers::META));
        assert!(!frame.modifiers.contains(UiActionModifiers::CONTROL));
        assert_eq!(frame.chords.len(), 1);
        assert_eq!(frame.chords[0].key, "KeyS");
        assert!(frame.chords[0].modifiers.contains(UiActionModifiers::META));
    }
}

#[test]
fn editing_accelerators_survive_release_before_the_frame_runs() {
    for (macos, accelerator) in [(false, "ControlLeft"), (true, "MetaLeft")] {
        for key in ["KeyA", "KeyC", "KeyV", "KeyZ"] {
            let mut input = WindowInputFrame::new(WindowId(2));
            for (name, pressed) in [
                (accelerator, true),
                (key, true),
                (key, false),
                (accelerator, false),
            ] {
                input.ingest(&WindowEventKind::KeyboardInput {
                    control_path: format!("Keyboard/{name}"),
                    pressed,
                });
            }
            let frame = only_step(&input, macos);
            match key {
                "KeyA" => assert!(frame.select_all),
                "KeyC" => assert_eq!(frame.clipboard, Some(ClipboardIntent::Copy)),
                "KeyV" => assert_eq!(frame.clipboard, Some(ClipboardIntent::Paste)),
                "KeyZ" => assert_eq!(frame.history, Some(HistoryStep::Back)),
                _ => unreachable!(),
            }
        }
    }
}

#[test]
fn later_modifiers_do_not_turn_an_earlier_letter_into_an_accelerator() {
    let frame = keys(&["KeyA", "ControlLeft"], false);
    assert!(!frame.select_all);
    assert_eq!(frame.chords[0].modifiers, UiActionModifiers::EMPTY);
}

#[test]
fn word_selection_keeps_shift_and_control_when_released_in_the_same_frame() {
    let mut input = WindowInputFrame::new(WindowId(2));
    for (name, pressed) in [
        ("ControlLeft", true),
        ("ShiftRight", true),
        ("ArrowLeft", true),
        ("ArrowLeft", false),
        ("ShiftRight", false),
        ("ControlLeft", false),
    ] {
        input.ingest(&WindowEventKind::KeyboardInput {
            control_path: format!("Keyboard/{name}"),
            pressed,
        });
    }
    let frame = only_step(&input, false);
    assert!(frame.edit_keys.word && frame.edit_keys.extend && frame.edit_keys.left);
    assert_eq!(
        action_modifiers(input.modifiers()),
        UiActionModifiers::EMPTY
    );
}
