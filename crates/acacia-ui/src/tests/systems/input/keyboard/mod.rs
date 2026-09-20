use super::*;
use acacia_window::WindowEventKind;

#[test]
fn released_chords_keep_their_modifiers_until_the_frame_is_consumed() {
    for (macos, modifier) in [(false, "LeftCtrl"), (true, "LeftSuper")] {
        for key in ["A", "C", "Z"] {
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
            let frame = from_window(&input, macos);
            match key {
                "A" => assert!(frame.select_all),
                "C" => assert_eq!(frame.clipboard, Some(ClipboardIntent::Copy)),
                "Z" => assert!(matches!(frame.history, Some(HistoryStep::Back))),
                _ => unreachable!(),
            }
            assert_eq!(modifiers(&input), UiActionModifiers::EMPTY);
            input.begin_frame();
            let next = from_window(&input, macos);
            assert!(!next.select_all && next.clipboard.is_none() && next.history.is_none());
        }
    }
}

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
        assert_eq!(frame.chords.len(), 1);
        assert_eq!(frame.chords[0].key, "S");
        assert!(frame.chords[0].modifiers.contains(UiActionModifiers::META));
    }
}

#[test]
fn editing_accelerators_survive_release_before_the_frame_runs() {
    for (macos, accelerator) in [(false, "LeftCtrl"), (true, "LeftSuper")] {
        for key in ["A", "C", "V", "Z"] {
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
            let frame = from_window(&input, macos);
            match key {
                "A" => assert!(frame.select_all),
                "C" => assert_eq!(frame.clipboard, Some(ClipboardIntent::Copy)),
                "V" => assert_eq!(frame.clipboard, Some(ClipboardIntent::Paste)),
                "Z" => assert_eq!(frame.history, Some(HistoryStep::Back)),
                _ => unreachable!(),
            }
        }
    }
}

#[test]
fn later_modifiers_do_not_turn_an_earlier_letter_into_an_accelerator() {
    let frame = keys(&["A", "LeftCtrl"], false);
    assert!(!frame.select_all);
    assert_eq!(frame.chords[0].modifiers, UiActionModifiers::EMPTY);
}

#[test]
fn word_selection_keeps_shift_and_control_when_released_in_the_same_frame() {
    let mut input = WindowInputFrame::new(WindowId(2));
    for (name, pressed) in [
        ("LeftCtrl", true),
        ("RightShift", true),
        ("ArrowLeft", true),
        ("ArrowLeft", false),
        ("RightShift", false),
        ("LeftCtrl", false),
    ] {
        input.ingest(&WindowEventKind::KeyboardInput {
            control_path: format!("Keyboard/{name}"),
            pressed,
        });
    }
    let frame = from_window(&input, false);
    assert!(frame.edit_keys.word && frame.edit_keys.extend && frame.edit_keys.left);
    assert_eq!(modifiers(&input), UiActionModifiers::EMPTY);
}
