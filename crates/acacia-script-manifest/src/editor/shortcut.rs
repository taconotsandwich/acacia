//! The chord a declared shortcut names, as in `Ctrl+Shift+B`: modifiers,
//! then one key, joined by `+`. `Ctrl` (or `Cmd`) is the primary modifier,
//! Command on macOS and Control elsewhere, as the editor's own menu
//! shortcuts are.

use std::fmt;

/// The keys a chord may name: the spellings accepted, ignoring case, the
/// key's `Keyboard/<name>` control name, and how the editor writes it.
const KEYS: &[(&[&str], &str, &str)] = &[
    (&["Space"], "Space", "Space"),
    (&["Enter", "Return"], "Enter", "Enter"),
    (&["Escape", "Esc"], "Escape", "Escape"),
    (&["Tab"], "Tab", "Tab"),
    (&["Backspace"], "Backspace", "Backspace"),
    (&["Delete", "Del"], "Delete", "Delete"),
    (&["Insert"], "Insert", "Insert"),
    (&["Home"], "Home", "Home"),
    (&["End"], "End", "End"),
    (&["PageUp"], "PageUp", "PageUp"),
    (&["PageDown"], "PageDown", "PageDown"),
    (&["Up", "ArrowUp"], "ArrowUp", "Up"),
    (&["Down", "ArrowDown"], "ArrowDown", "Down"),
    (&["Left", "ArrowLeft"], "ArrowLeft", "Left"),
    (&["Right", "ArrowRight"], "ArrowRight", "Right"),
    (&["Comma", ","], "Comma", "Comma"),
    (&["Period", "."], "Period", "Period"),
    (&["Slash", "/"], "Slash", "Slash"),
    (&["Semicolon", ";"], "Semicolon", "Semicolon"),
    (&["Quote", "'"], "Quote", "Quote"),
    (&["BracketLeft", "["], "BracketLeft", "BracketLeft"),
    (&["BracketRight", "]"], "BracketRight", "BracketRight"),
    (&["Backslash", "\\"], "Backslash", "Backslash"),
    (&["Minus", "-"], "Minus", "Minus"),
    (&["Equal", "="], "Equal", "Equal"),
    (&["Backquote", "`"], "Backquote", "Backquote"),
];

/// Error returned when parsing a [`ShortcutChord`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ShortcutParseError {
    #[error("it names no key")]
    MissingKey,
    #[error("it has an empty part")]
    EmptyPart,
    #[error("'{0}' is not Ctrl, Shift or Alt")]
    UnknownModifier(String),
    #[error("it names '{0}' twice")]
    DuplicateModifier(String),
    #[error("'{0}' is not a key a shortcut can name")]
    UnknownKey(String),
}

/// A parsed shortcut chord.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ShortcutChord {
    /// The key's control name: the chord fires on `Keyboard/<key>`.
    pub key: String,
    /// Command on macOS, Control elsewhere.
    pub primary: bool,
    pub shift: bool,
    pub alt: bool,
}

impl ShortcutChord {
    /// Parse `text`, as in `Ctrl+Shift+B`, `F5` or `Alt+Left`.
    pub fn parse(text: &str) -> Result<Self, ShortcutParseError> {
        let mut chord = Self {
            key: String::new(),
            primary: false,
            shift: false,
            alt: false,
        };
        let parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let Some((key, modifiers)) = parts.split_last() else {
            return Err(ShortcutParseError::MissingKey);
        };
        for modifier in modifiers {
            let flag = match modifier.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "cmd" | "command" => &mut chord.primary,
                "shift" => &mut chord.shift,
                "alt" | "option" => &mut chord.alt,
                "" => return Err(ShortcutParseError::EmptyPart),
                _ => return Err(ShortcutParseError::UnknownModifier((*modifier).to_string())),
            };
            if std::mem::replace(flag, true) {
                return Err(ShortcutParseError::DuplicateModifier((*modifier).to_string()));
            }
        }
        chord.key = key_name(key).ok_or_else(|| {
            if key.is_empty() {
                ShortcutParseError::MissingKey
            } else {
                ShortcutParseError::UnknownKey((*key).to_string())
            }
        })?;
        Ok(chord)
    }

    /// The control path a key press reports for this chord's key.
    pub fn control_path(&self) -> String {
        format!("Keyboard/{}", self.key)
    }
}

/// The chord as the editor writes it, modifiers in a fixed order, so two
/// spellings of one chord read the same.
impl fmt::Display for ShortcutChord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (held, name) in [(self.primary, "Ctrl+"), (self.shift, "Shift+"), (self.alt, "Alt+")] {
            if held {
                f.write_str(name)?;
            }
        }
        let shown = KEYS
            .iter()
            .find(|(_, control, _)| *control == self.key)
            .map(|(_, _, shown)| *shown)
            .or_else(|| self.key.strip_prefix("Key"))
            .or_else(|| self.key.strip_prefix("Digit"))
            .unwrap_or(&self.key);
        f.write_str(shown)
    }
}

fn key_name(key: &str) -> Option<String> {
    let mut chars = key.chars();
    if let (Some(single), None) = (chars.next(), chars.next()) {
        if single.is_ascii_alphabetic() {
            return Some(format!("Key{}", single.to_ascii_uppercase()));
        }
        if single.is_ascii_digit() {
            return Some(format!("Digit{single}"));
        }
    }
    if let Some(number) = key
        .strip_prefix(['F', 'f'])
        .and_then(|digits| digits.parse::<u8>().ok())
        .filter(|number| (1..=12).contains(number))
    {
        return Some(format!("F{number}"));
    }
    KEYS.iter()
        .find(|(spellings, _, _)| spellings.iter().any(|spelling| spelling.eq_ignore_ascii_case(key)))
        .map(|(_, control, _)| (*control).to_string())
}

#[cfg(test)]
#[path = "../tests/editor_shortcuts.rs"]
mod tests;
