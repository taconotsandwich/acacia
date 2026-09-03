use acacia_ui_text::TextAffinity;
use unicode_segmentation::UnicodeSegmentation;

mod selection;

pub use selection::TextSelection;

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
    /// Whether the navigation keys extend the selection instead of collapsing
    /// it. Held shift, and never an edit of its own.
    pub extend: bool,
}

impl TextEditKeys {
    /// Whether any edit key fired this frame. `extend` is a modifier on the
    /// others, so holding shift alone edits nothing.
    pub fn any(&self) -> bool {
        self.backspace || self.delete || self.left || self.right || self.home || self.end
    }
}

/// Apply this frame's caret navigation, deletions, and inserted text to
/// `(text, selection)`, returning the new `(text, selection)`. Navigation and
/// deletion are applied first, then printable characters replace whatever is
/// still selected.
///
/// Offsets are UTF-8 byte positions. Navigation and deletion stop at extended
/// grapheme-cluster boundaries, so combining marks and emoji sequences remain
/// intact. Control characters in `typed` are ignored.
pub fn apply_text_edit(
    text: &str,
    selection: TextSelection,
    typed: &str,
    keys: TextEditKeys,
) -> (String, TextSelection) {
    let mut text = text.to_owned();
    let mut selection = selection.clamped(&text);

    if keys.home {
        selection.place(0, TextAffinity::Downstream, keys.extend);
    }
    if keys.end {
        selection.place(text.len(), TextAffinity::Downstream, keys.extend);
    }
    if keys.left {
        // A range collapses to the edge the key points at rather than moving a
        // cluster past it; extending keeps growing from the focus.
        let offset = if selection.is_empty() || keys.extend {
            previous_grapheme_boundary(&text, selection.caret())
        } else {
            selection.range().start
        };
        selection.place(offset, TextAffinity::Downstream, keys.extend);
    }
    if keys.right {
        let offset = if selection.is_empty() || keys.extend {
            next_grapheme_boundary(&text, selection.caret())
        } else {
            selection.range().end
        };
        selection.place(offset, TextAffinity::Downstream, keys.extend);
    }
    if keys.backspace {
        let range = if selection.is_empty() {
            previous_grapheme_boundary(&text, selection.caret())..selection.caret()
        } else {
            selection.range()
        };
        selection = delete_range(&mut text, range);
    }
    if keys.delete {
        let range = if selection.is_empty() {
            selection.caret()..next_grapheme_boundary(&text, selection.caret())
        } else {
            selection.range()
        };
        selection = delete_range(&mut text, range);
    }

    let committed: String = typed.chars().filter(|ch| !ch.is_control()).collect();
    if !committed.is_empty() {
        let range = selection.range();
        text.replace_range(range.clone(), &committed);
        selection = TextSelection::collapsed(range.start + committed.len());
    }

    (text, selection)
}

/// Cut `range` out of `text` and leave a caret where it was, or leave both
/// untouched when the range is empty.
fn delete_range(text: &mut String, range: std::ops::Range<usize>) -> TextSelection {
    if range.is_empty() {
        return TextSelection::collapsed(range.start);
    }
    text.replace_range(range.clone(), "");
    TextSelection::collapsed(range.start)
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
