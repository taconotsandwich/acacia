use super::super::play::{play_key_name, play_text_input, update_play_buttons};

#[test]
fn play_buttons_name_every_mapped_pointer_button_and_ignore_the_rest() {
    // Each pointer button the Game View bridge forwards has one runtime name,
    // and pressing then releasing it round-trips the held set to empty.
    for (button, name) in [
        ("left", "LeftButton"),
        ("right", "RightButton"),
        ("middle", "MiddleButton"),
        ("back", "Button4"),
        ("forward", "Button5"),
    ] {
        let mut held = Vec::new();
        assert_eq!(
            update_play_buttons(&mut held, button, "down"),
            vec![name.to_string()],
            "{button} down"
        );
        assert_eq!(held, vec![name.to_string()], "{button} held");
        assert!(
            update_play_buttons(&mut held, button, "up").is_empty(),
            "{button} up"
        );
        assert!(held.is_empty(), "{button} released");
    }

    // Anything else -- an empty name or a differently cased one -- has no
    // runtime mapping and must leave the held set untouched.
    for unknown in ["", "Left", "Back"] {
        let mut held = vec!["LeftButton".to_string()];
        let expected = vec!["LeftButton".to_string()];
        assert_eq!(
            update_play_buttons(&mut held, unknown, "down"),
            expected,
            "{unknown:?} down"
        );
        assert_eq!(
            update_play_buttons(&mut held, unknown, "up"),
            expected,
            "{unknown:?} up"
        );
        assert_eq!(held, expected, "{unknown:?} held");
    }
}

/// The back and forward buttons reach the game by the names a built game
/// reads them by, `Mouse/Button4` and `Mouse/Button5`.
#[test]
fn back_button_reaches_the_child_as_button4() {
    use acacia_editor::play::{PlayInput, PlayViewport};
    let backend = crate::test_play_backend::Backend::default();
    let inputs = std::sync::Arc::clone(&backend.inputs);
    let mut session = crate::test_play_backend::session(backend);
    session.enter_play_mode().unwrap();
    session
        .set_play_viewport(PlayViewport {
            focused: true,
            ..PlayViewport::default()
        })
        .unwrap();
    inputs.lock().unwrap().clear();
    let mut input = crate::viewport_input::ViewportInput::default();
    for edge in [("back", "down"), ("forward", "down"), ("back", "up")] {
        input.forward_game_pointer(&mut session, [2.0, 4.0], Some(edge));
    }
    let held = inputs
        .lock()
        .unwrap()
        .iter()
        .filter_map(|sent| match sent {
            PlayInput::Pointer { buttons, .. } => Some(buttons.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        held,
        [vec!["Button4"], vec!["Button4", "Button5"], vec!["Button5"]]
    );
}

#[test]
fn play_buttons_stay_unique_and_release_on_any_non_down_kind() {
    let mut held = Vec::new();
    update_play_buttons(&mut held, "left", "down");
    update_play_buttons(&mut held, "right", "down");

    // An auto-repeated press must not duplicate the held entry.
    let pressed = update_play_buttons(&mut held, "left", "down");
    assert_eq!(
        pressed,
        vec!["LeftButton".to_string(), "RightButton".to_string()]
    );

    // Releasing a button that is not held is a no-op, and every kind other
    // than "down" counts as a release -- there is no third pointer phase.
    assert_eq!(update_play_buttons(&mut held, "middle", "up"), pressed);
    assert_eq!(
        update_play_buttons(&mut held, "left", "cancel"),
        vec!["RightButton".to_string()]
    );
    assert!(update_play_buttons(&mut held, "right", "").is_empty());
}

#[test]
fn play_key_names_uppercase_letters_and_prefix_digits() {
    for (text, name) in [("w", "W"), ("W", "W"), ("a", "A"), ("z", "Z")] {
        assert_eq!(play_key_name(text).as_deref(), Some(name), "key {text:?}");
    }
    for (text, name) in [("0", "Alpha0"), ("7", "Alpha7"), ("9", "Alpha9")] {
        assert_eq!(play_key_name(text).as_deref(), Some(name), "key {text:?}");
    }
}

/// Each named key text the Game View can send, and the key name it sends.
const NAMED_KEYS: &[(&str, &str)] = &[
    ("Return", "Enter"),
    ("Enter", "Enter"),
    ("Escape", "Escape"),
    ("Esc", "Escape"),
    ("Tab", "Tab"),
    ("Backspace", "Backspace"),
    ("Left", "ArrowLeft"),
    ("ArrowLeft", "ArrowLeft"),
    ("Right", "ArrowRight"),
    ("ArrowRight", "ArrowRight"),
    ("Up", "ArrowUp"),
    ("ArrowUp", "ArrowUp"),
    ("Down", "ArrowDown"),
    ("ArrowDown", "ArrowDown"),
    ("Shift", "LeftShift"),
    ("LeftShift", "LeftShift"),
    ("RightShift", "RightShift"),
    ("Control", "LeftCtrl"),
    ("Ctrl", "LeftCtrl"),
    ("LeftControl", "LeftCtrl"),
    ("LeftCtrl", "LeftCtrl"),
    ("RightControl", "RightCtrl"),
    ("RightCtrl", "RightCtrl"),
    ("Alt", "LeftAlt"),
    ("Option", "LeftAlt"),
    ("LeftAlt", "LeftAlt"),
    ("RightAlt", "RightAlt"),
    ("Meta", "LeftSuper"),
    ("Command", "LeftSuper"),
    ("Super", "LeftSuper"),
    ("LeftSuper", "LeftSuper"),
];

#[test]
fn play_key_names_cover_every_named_key_alias() {
    for &(text, name) in NAMED_KEYS {
        assert_eq!(play_key_name(text).as_deref(), Some(name), "key {text:?}");
    }

    // The lookup trims first, so padded key text still resolves.
    assert_eq!(play_key_name(" Tab ").as_deref(), Some("Tab"));
}

/// The play child refuses a key name the game's input does not know, so
/// every name the Game View sends must be one of its own.
#[cfg(feature = "editor-package-acacia-input")]
#[test]
fn play_key_names_are_ones_the_play_child_accepts() {
    let texts = NAMED_KEYS.iter().map(|&(text, _)| text);
    for text in texts.chain([" ", "a", "Z", "0", "9"]) {
        let name = play_key_name(text).expect("the text names a key");
        assert_eq!(
            acacia_input::injection::controls::validate_key(&name),
            Ok(()),
            "{text:?} is sent as {name:?}"
        );
    }
}

#[test]
fn play_key_names_treat_a_lone_space_as_the_space_key() {
    assert_eq!(play_key_name(" ").as_deref(), Some("Space"));

    // Every other blank text -- empty, padded, or another whitespace glyph --
    // is not a key press at all.
    for text in ["", "  ", "\t", "\n", "\r\n"] {
        assert_eq!(play_key_name(text), None, "key {text:?}");
    }
}

#[test]
fn play_key_names_reject_typing_and_keep_raw_control_text() {
    // Printable text that is neither a single alphanumeric nor a named key is
    // typing, so it is routed as text input instead of a key name.
    for text in ["Hero", "F1", "ab", "-", "\u{e9}"] {
        assert_eq!(play_key_name(text), None, "key {text:?}");
    }

    // Control text can never be typed, so the key name falls through to the
    // trimmed text rather than dropping the event.
    assert_eq!(play_key_name("\u{1b}").as_deref(), Some("\u{1b}"));
    assert_eq!(play_key_name("\u{8}").as_deref(), Some("\u{8}"));
}

#[test]
fn play_text_input_rejects_empty_named_and_control_text() {
    assert_eq!(play_text_input(""), None);
    for text in ["Return", "Escape", "Ctrl", "Command"] {
        assert_eq!(play_text_input(text), None, "text {text:?}");
    }
    for text in ["\n", "\u{1b}", "a\u{7}b"] {
        assert_eq!(play_text_input(text), None, "text {text:?}");
    }
    for text in ["Hero", " ", "w", "-"] {
        assert_eq!(
            play_text_input(text).as_deref(),
            Some(text),
            "text {text:?}"
        );
    }
}
