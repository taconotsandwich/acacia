use super::*;

/// A native menu accelerator names its key by W3C code, which control names
/// such as `Alpha1` and `LeftBracket` are not.
#[test]
fn shortcut_keys_name_the_w3c_code_a_native_accelerator_takes() {
    let cases = [
        ("Keyboard/A", "KeyA"),
        ("Keyboard/Alpha0", "Digit0"),
        ("Keyboard/Alpha1", "Digit1"),
        ("Keyboard/LeftBracket", "BracketLeft"),
        ("Keyboard/RightBracket", "BracketRight"),
        ("Keyboard/Equals", "Equal"),
        ("Keyboard/BackQuote", "Backquote"),
        ("Keyboard/Comma", "Comma"),
        ("Keyboard/F2", "F2"),
    ];
    let wrong: Vec<_> = cases
        .iter()
        .map(|(key, code)| (*key, shortcut_key_code(key), *code))
        .filter(|(_, found, code)| *found != Some(*code))
        .collect();
    assert!(wrong.is_empty(), "{wrong:?}");
    assert_eq!(shortcut_key_code("Keyboard/Unknown"), None);
}
