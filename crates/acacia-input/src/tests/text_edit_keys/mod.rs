use super::*;

#[test]
fn standalone_text_edit_keys_and_ime_match_regardless_of_modifier() {
    for path in [
        "Keyboard/Backspace",
        "Keyboard/Delete",
        "Keyboard/Home",
        "Keyboard/End",
        "Keyboard/ArrowLeft",
        "Keyboard/ArrowRight",
        "Keyboard/ArrowUp",
        "Keyboard/ArrowDown",
        "Keyboard/Convert",
        "Ime/Preedit",
    ] {
        assert!(is_non_rebindable_text_edit_key(path, false), "{path}");
        assert!(is_non_rebindable_text_edit_key(path, true), "{path}");
    }
}

#[test]
fn clipboard_and_undo_shortcuts_require_primary_modifier() {
    for path in [
        "Keyboard/KeyC",
        "Keyboard/KeyV",
        "Keyboard/KeyX",
        "Keyboard/KeyA",
        "Keyboard/KeyZ",
    ] {
        assert!(!is_non_rebindable_text_edit_key(path, false), "{path}");
        assert!(is_non_rebindable_text_edit_key(path, true), "{path}");
    }
    assert!(!is_non_rebindable_text_edit_key("Keyboard/Space", true));
    assert!(!is_non_rebindable_text_edit_key("Gamepad/South", true));
}
