//! Classification of keyboard control paths that stay non-rebindable while a
//! text-input claim is active (`Backspace`, `Delete`, `Home`, `End`, arrows,
//! IME composition keys, and `Ctrl/Cmd+C/V/X/A/Z`).

/// Returns `true` if `path` names any control on the `Keyboard` or `Ime` device layout.
pub fn is_keyboard_control_path(path: &str) -> bool {
    path.starts_with("Keyboard/") || path.starts_with("Ime/")
}

/// Returns `true` if `path` names a primary accelerator modifier (`Ctrl` or `Cmd/Meta`).
pub fn is_primary_modifier_path(path: &str) -> bool {
    let key = path.strip_prefix("Keyboard/").unwrap_or(path);
    matches_any_ignore_ascii_case(key, &["ControlLeft", "ControlRight", "MetaLeft", "MetaRight"])
}

/// Returns `true` if `path` is one of the standard clipboard / selection / undo letters.
pub fn is_text_edit_shortcut_letter(path: &str) -> bool {
    let key = path.strip_prefix("Keyboard/").unwrap_or(path);
    matches_any_ignore_ascii_case(key, &["KeyC", "KeyV", "KeyX", "KeyA", "KeyZ", "C", "V", "X", "A", "Z"])
}

/// Returns `true` if `path` is a text-editing navigation/deletion/IME control, or
/// (when `primary_modifier_held` is `true`) one of `Ctrl/Cmd + C/V/X/A/Z`.
pub fn is_non_rebindable_text_edit_key(path: &str, primary_modifier_held: bool) -> bool {
    if path.starts_with("Ime/") {
        return true;
    }
    let Some(key) = path.strip_prefix("Keyboard/") else {
        return false;
    };
    if matches_any_ignore_ascii_case(
        key,
        &[
            "Backspace",
            "NumpadBackspace",
            "Delete",
            "Home",
            "End",
            "ArrowLeft",
            "ArrowRight",
            "ArrowUp",
            "ArrowDown",
            "LeftArrow",
            "RightArrow",
            "UpArrow",
            "DownArrow",
            "Convert",
            "NonConvert",
            "KanjiMode",
            "KanaMode",
            "JunjaMode",
            "HanjaMode",
            "ImeOn",
            "ImeOff",
            "Compose",
            "Process",
        ],
    ) {
        return true;
    }
    primary_modifier_held && is_text_edit_shortcut_letter(path)
}

/// Returns `true` if `path` is a directional arrow key used for both caret motion and UI navigation.
pub fn is_arrow_key_path(path: &str) -> bool {
    let Some(key) = path.strip_prefix("Keyboard/") else {
        return false;
    };
    matches_any_ignore_ascii_case(
        key,
        &[
            "ArrowLeft",
            "ArrowRight",
            "ArrowUp",
            "ArrowDown",
            "LeftArrow",
            "RightArrow",
            "UpArrow",
            "DownArrow",
        ],
    )
}

/// Normalizes a raw key name or full control path to `"Keyboard/<Name>"`.
pub fn normalize_keyboard_control_path(name_or_path: &str) -> String {
    if name_or_path.contains('/') {
        name_or_path.to_owned()
    } else {
        format!("Keyboard/{name_or_path}")
    }
}

fn matches_any_ignore_ascii_case(candidate: &str, names: &[&str]) -> bool {
    names.iter().any(|name| candidate.eq_ignore_ascii_case(name))
}

#[cfg(test)]
#[path = "tests/text_edit_keys/mod.rs"]
mod tests;
