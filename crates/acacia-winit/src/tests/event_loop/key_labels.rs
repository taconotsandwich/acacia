//! A platform layout labels the writing-system keys, as their keycaps
//! print them.

use super::*;

#[test]
fn writing_system_keys_end_at_slash() {
    assert_eq!(KEY_NAMES[WRITING_SYSTEM_KEYS - 1], "Slash");
    assert_eq!(KEY_NAMES[WRITING_SYSTEM_KEYS], "AltLeft");
}

#[test]
fn layout_labels_print_letters_as_capitals_and_skip_unprintable_keys() {
    let mut asked = Vec::new();
    let labels = labels_from(|code| {
        asked.push(code);
        let text = match code {
            KeyCode::KeyW => "z",
            KeyCode::Digit1 => "&",
            KeyCode::Minus => "ß",
            KeyCode::KeyA => "\u{1b}",
            KeyCode::KeyS => "",
            _ => return None,
        };
        Some(text.to_owned())
    });

    assert_eq!(labels.label("KeyW"), Some("Z"));
    assert_eq!(labels.label("Digit1"), Some("&"));
    assert_eq!(
        labels.label("Minus"),
        Some("ß"),
        "SS is not what the key prints"
    );
    assert_eq!(
        labels.label("KeyA"),
        Some("A"),
        "a control character is no label"
    );
    assert_eq!(labels.label("KeyS"), Some("S"), "nor is nothing");
    assert_eq!(asked.len(), WRITING_SYSTEM_KEYS);
    assert!(!asked.contains(&KeyCode::Space));
}
