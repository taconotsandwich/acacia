/// Which editing keys fired this frame. Printable characters arrive separately
/// as committed text (winit's `TextInput`), never through these flags.
#[derive(Default, Clone, Copy, Debug)]
pub struct TextEditKeys {
    pub backspace: bool,
    pub delete: bool,
    pub left: bool,
    pub right: bool,
    pub home: bool,
    pub end: bool,
}

impl TextEditKeys {
    /// Whether any edit key fired this frame.
    pub fn any(&self) -> bool {
        self.backspace || self.delete || self.left || self.right || self.home || self.end
    }
}

/// Apply this frame's caret navigation, deletions, and inserted text to
/// `(text, caret)`, returning the new `(text, caret)`. Navigation and deletion
/// are applied first, then printable characters are inserted at the caret.
/// `caret` is a char index in `0..=text.chars().count()`; control characters in
/// `typed` are ignored (IME/composition is out of scope for v1).
pub fn apply_text_edit(
    text: &str,
    caret: usize,
    typed: &str,
    keys: TextEditKeys,
) -> (String, usize) {
    let mut chars: Vec<char> = text.chars().collect();
    let mut caret = caret.min(chars.len());

    if keys.home {
        caret = 0;
    }
    if keys.end {
        caret = chars.len();
    }
    if keys.left {
        caret = caret.saturating_sub(1);
    }
    if keys.right && caret < chars.len() {
        caret += 1;
    }
    if keys.backspace && caret > 0 {
        chars.remove(caret - 1);
        caret -= 1;
    }
    if keys.delete && caret < chars.len() {
        chars.remove(caret);
    }

    for ch in typed.chars() {
        if ch.is_control() {
            continue;
        }
        chars.insert(caret, ch);
        caret += 1;
    }

    (chars.into_iter().collect(), caret)
}

#[cfg(test)]
#[path = "tests/text/mod.rs"]
mod tests;
