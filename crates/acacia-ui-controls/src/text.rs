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
mod tests {
    use super::*;

    #[test]
    fn text_edit_inserts_typed_characters_at_caret() {
        let (text, caret) = apply_text_edit("ac", 1, "b", TextEditKeys::default());
        assert_eq!(text, "abc");
        assert_eq!(caret, 2);
    }

    #[test]
    fn text_edit_ignores_control_characters() {
        let keys = TextEditKeys::default();
        let (text, caret) = apply_text_edit("", 0, "\u{8}\t\r\n", keys);
        assert_eq!(text, "");
        assert_eq!(caret, 0);
    }

    #[test]
    fn text_edit_backspace_removes_before_caret() {
        let keys = TextEditKeys {
            backspace: true,
            ..Default::default()
        };
        let (text, caret) = apply_text_edit("abc", 2, "", keys);
        assert_eq!(text, "ac");
        assert_eq!(caret, 1);
    }

    #[test]
    fn text_edit_delete_removes_at_caret() {
        let keys = TextEditKeys {
            delete: true,
            ..Default::default()
        };
        let (text, caret) = apply_text_edit("abc", 1, "", keys);
        assert_eq!(text, "ac");
        assert_eq!(caret, 1);
    }

    #[test]
    fn text_edit_navigation_moves_caret_only() {
        let left = TextEditKeys {
            left: true,
            ..Default::default()
        };
        assert_eq!(apply_text_edit("abc", 2, "", left), ("abc".to_owned(), 1));
        let right = TextEditKeys {
            right: true,
            ..Default::default()
        };
        assert_eq!(apply_text_edit("abc", 1, "", right), ("abc".to_owned(), 2));
        let home = TextEditKeys {
            home: true,
            ..Default::default()
        };
        assert_eq!(apply_text_edit("abc", 3, "", home), ("abc".to_owned(), 0));
        let end = TextEditKeys {
            end: true,
            ..Default::default()
        };
        assert_eq!(apply_text_edit("abc", 0, "", end), ("abc".to_owned(), 3));
    }

    #[test]
    fn text_edit_navigation_clamps_at_bounds() {
        let left = TextEditKeys {
            left: true,
            ..Default::default()
        };
        assert_eq!(apply_text_edit("abc", 0, "", left).1, 0);
        let right = TextEditKeys {
            right: true,
            ..Default::default()
        };
        assert_eq!(apply_text_edit("abc", 3, "", right).1, 3);
    }
}
