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
