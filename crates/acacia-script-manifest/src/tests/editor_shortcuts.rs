use super::*;
use crate::editor::{DeclarationError, parse_declarations};
use serde_json::json;

#[test]
fn chords_parse_to_a_control_and_print_in_one_spelling() {
    for (text, control, shown) in [
        ("Ctrl+Shift+B", "Keyboard/KeyB", "Ctrl+Shift+B"),
        ("shift+cmd+b", "Keyboard/KeyB", "Ctrl+Shift+B"),
        ("Option+Left", "Keyboard/ArrowLeft", "Alt+Left"),
        ("F6", "Keyboard/F6", "F6"),
        ("Ctrl+1", "Keyboard/Digit1", "Ctrl+1"),
        ("Tab", "Keyboard/Tab", "Tab"),
        ("Ctrl+ /", "Keyboard/Slash", "Ctrl+Slash"),
        ("Ctrl+[", "Keyboard/BracketLeft", "Ctrl+BracketLeft"),
        ("alt+equal", "Keyboard/Equal", "Alt+Equal"),
    ] {
        let chord = ShortcutChord::parse(text).unwrap();
        assert_eq!(chord.control_path(), control, "{text}");
        assert_eq!(chord.to_string(), shown, "{text}");
    }
    let chord = ShortcutChord::parse("Alt+Shift+Ctrl+Escape").unwrap();
    assert!(chord.primary && chord.shift && chord.alt);
}

#[test]
fn chords_without_one_known_key_are_refused() {
    for (text, expected, reason) in [
        ("", ShortcutParseError::MissingKey, "no key"),
        ("Ctrl+", ShortcutParseError::MissingKey, "no key"),
        ("Ctrl++B", ShortcutParseError::EmptyPart, "empty part"),
        (
            "Hyper+B",
            ShortcutParseError::UnknownModifier("Hyper".to_string()),
            "'Hyper' is not Ctrl, Shift or Alt",
        ),
        (
            "Ctrl+Cmd+B",
            ShortcutParseError::DuplicateModifier("Cmd".to_string()),
            "twice",
        ),
        (
            "Ctrl+F13",
            ShortcutParseError::UnknownKey("F13".to_string()),
            "'F13' is not a key",
        ),
        (
            "Ctrl+BB",
            ShortcutParseError::UnknownKey("BB".to_string()),
            "'BB' is not a key",
        ),
        (
            "Ctrl+LeftBracket",
            ShortcutParseError::UnknownKey("LeftBracket".to_string()),
            "'LeftBracket' is not a key",
        ),
    ] {
        let error = ShortcutChord::parse(text).unwrap_err();
        assert_eq!(error, expected, "{text}");
        assert!(error.to_string().contains(reason), "{text}: {error}");
    }
}

#[test]
fn a_declared_shortcut_must_name_a_chord() {
    let document = json!({"shortcuts": [{"commandId": "acme.bake", "shortcut": "Ctrl+Hyper"}]});

    let error = parse_declarations(&document.to_string()).unwrap_err();

    assert!(
        matches!(
            &error,
            DeclarationError::InvalidShortcut {
                command_id,
                shortcut,
                reason: ShortcutParseError::UnknownKey(key),
            } if command_id == "acme.bake" && shortcut == "Ctrl+Hyper" && key == "Hyper"
        ),
        "{error}"
    );
}

#[test]
fn one_chord_spelled_two_ways_conflicts_but_not_across_windows() {
    let document = |shortcuts: serde_json::Value| json!({ "shortcuts": shortcuts }).to_string();

    let error = parse_declarations(&document(json!([
        {"commandId": "left", "shortcut": "Ctrl+Shift+B"},
        {"commandId": "right", "shortcut": "shift+cmd+b"},
    ])))
    .unwrap_err();
    assert!(
        matches!(
            &error,
            DeclarationError::DuplicateIdentity {
                kind: "shortcut chord",
                id,
                ..
            } if id == "Ctrl+Shift+B"
        ),
        "{error}"
    );

    let error = parse_declarations(&document(json!([
        {"commandId": "left", "shortcut": "Tab", "context": "acme.palette"},
        {"commandId": "right", "shortcut": "tab", "context": "acme.palette"},
    ])))
    .unwrap_err();
    assert!(
        matches!(
            &error,
            DeclarationError::DuplicateIdentity {
                kind: "shortcut chord",
                id,
                ..
            } if id == "Tab in acme.palette"
        ),
        "{error}"
    );

    let declarations = parse_declarations(&document(json!([
        {"commandId": "everywhere", "shortcut": "Tab"},
        {"commandId": "palette", "shortcut": "Tab", "context": "acme.palette"},
        {"commandId": "outliner", "shortcut": "Tab", "context": "acme.outliner"},
    ])))
    .unwrap();
    assert_eq!(declarations.shortcuts[1].context.as_deref(), Some("acme.palette"));
}

#[test]
fn one_command_can_bind_a_shortcut_in_each_window_context() {
    let document = |shortcuts: serde_json::Value| json!({ "shortcuts": shortcuts }).to_string();

    let declarations = parse_declarations(&document(json!([
        {"commandId": "acme.next", "shortcut": "Ctrl+K", "context": "acme.winA"},
        {"commandId": "acme.next", "shortcut": "Ctrl+K", "context": "acme.winB"},
    ])))
    .unwrap();
    assert_eq!(declarations.shortcuts.len(), 2);
    assert_eq!(declarations.shortcuts[0].context.as_deref(), Some("acme.winA"));
    assert_eq!(declarations.shortcuts[1].context.as_deref(), Some("acme.winB"));

    let error = parse_declarations(&document(json!([
        {"commandId": "acme.next", "shortcut": "Ctrl+K", "context": "acme.winA"},
        {"commandId": "acme.next", "shortcut": "Ctrl+L", "context": "acme.winA"},
    ])))
    .unwrap_err();
    assert!(
        matches!(
            &error,
            DeclarationError::DuplicateIdentity {
                kind: "shortcut command",
                id,
                ..
            } if id == "acme.next in acme.winA"
        ),
        "{error}"
    );
}
