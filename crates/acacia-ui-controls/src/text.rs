use unicode_segmentation::UnicodeSegmentation;

/// Which editing keys fired this frame. Printable characters arrive separately
/// as committed text, never through these flags.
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
/// `caret` is a UTF-8 byte position. Navigation and deletion stop at extended
/// grapheme-cluster boundaries, so combining marks and emoji sequences remain
/// intact. Control characters in `typed` are ignored.
pub fn apply_text_edit(
    text: &str,
    caret: usize,
    typed: &str,
    keys: TextEditKeys,
) -> (String, usize) {
    let mut text = text.to_owned();
    let mut caret = clamp_grapheme_boundary(&text, caret);

    if keys.home {
        caret = 0;
    }
    if keys.end {
        caret = text.len();
    }
    if keys.left {
        caret = previous_grapheme_boundary(&text, caret);
    }
    if keys.right {
        caret = next_grapheme_boundary(&text, caret);
    }
    if keys.backspace && caret > 0 {
        let previous = previous_grapheme_boundary(&text, caret);
        text.replace_range(previous..caret, "");
        caret = previous;
    }
    if keys.delete && caret < text.len() {
        let next = next_grapheme_boundary(&text, caret);
        text.replace_range(caret..next, "");
    }

    let committed: String = typed.chars().filter(|ch| !ch.is_control()).collect();
    if !committed.is_empty() {
        text.insert_str(caret, &committed);
        caret += committed.len();
    }

    (text, caret)
}

/// The hint a field displays in place of content it does not have yet.
///
/// A field shows its placeholder only while both the committed value and the
/// IME preedit are empty; either one takes the field's display over. An empty
/// authored placeholder shows nothing.
///
/// The result is display-only. Callers paint it and never write it into the
/// document, the control value, or the text a script reads back -- which is why
/// this borrows `placeholder` and returns it unchanged rather than producing an
/// edited value.
pub fn placeholder_display<'a>(
    placeholder: &'a str,
    value: &str,
    preedit: &str,
) -> Option<&'a str> {
    if placeholder.is_empty() || !value.is_empty() || !preedit.is_empty() {
        return None;
    }
    Some(placeholder)
}

/// Clamp an arbitrary byte position to the preceding extended-grapheme
/// boundary in `text`.
pub fn clamp_grapheme_boundary(text: &str, byte: usize) -> usize {
    let byte = byte.min(text.len());
    if byte == text.len() {
        return byte;
    }
    text.grapheme_indices(true)
        .map(|(index, _)| index)
        .take_while(|&index| index <= byte)
        .last()
        .unwrap_or(0)
}

fn previous_grapheme_boundary(text: &str, byte: usize) -> usize {
    let byte = clamp_grapheme_boundary(text, byte);
    text.grapheme_indices(true)
        .map(|(index, _)| index)
        .take_while(|&index| index < byte)
        .last()
        .unwrap_or(0)
}

fn next_grapheme_boundary(text: &str, byte: usize) -> usize {
    let byte = clamp_grapheme_boundary(text, byte);
    text.grapheme_indices(true)
        .map(|(index, grapheme)| index + grapheme.len())
        .find(|&end| end > byte)
        .unwrap_or(text.len())
}

#[cfg(test)]
#[path = "tests/text/mod.rs"]
mod tests;
