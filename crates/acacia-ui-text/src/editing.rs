use crate::TextAffinity;
use unicode_segmentation::UnicodeSegmentation;

mod clipboard;
mod field;
mod history;
mod selection;
mod variant;
mod words;

use variant::{accepted_input, fitting, line_end, line_start, vertical_offset};
pub use variant::{mask_text, masked_offset, numeric_draft, unmasked_offset};

pub use clipboard::{
    ClipboardAction, ClipboardEdit, TextFieldPolicy, TextInputFilter, accepted_paste,
    apply_clipboard_action,
};
pub use field::{HistoryStep, TextComposition, TextFieldChange, TextFieldOp, TextFieldState};
pub use history::{TEXT_UNDO_DEPTH, TextEditHistory, TextEditKind, TextEditSnapshot};
pub use selection::TextSelection;

use words::{next_word_end, previous_word_start};

/// Which editing keys fired this frame. Printable characters arrive separately
/// as committed text, never through these flags.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextEditKeys {
    pub backspace: bool,
    pub delete: bool,
    pub left: bool,
    pub right: bool,
    pub up: bool,
    pub down: bool,
    pub home: bool,
    pub end: bool,
    /// Whether the navigation keys extend the selection instead of collapsing
    /// it. Held shift, and never an edit of its own.
    pub extend: bool,
    /// Whether the navigation and deletion keys work in whole words instead of
    /// clusters. Held control, and never an edit of its own.
    pub word: bool,
}

impl TextEditKeys {
    /// Whether any edit key fired this frame. `extend` and `word` are modifiers
    /// on the others, so holding shift or control alone edits nothing.
    pub fn any(&self) -> bool {
        self.backspace
            || self.delete
            || self.left
            || self.right
            || self.up
            || self.down
            || self.home
            || self.end
    }
}

/// Apply this frame's caret navigation, deletions, and inserted text to
/// `(text, selection)`, returning the new `(text, selection)`. Navigation and
/// deletion are applied first, then printable characters replace whatever is
/// still selected.
///
/// Offsets are UTF-8 byte positions. Navigation and deletion stop at extended
/// grapheme-cluster boundaries, so combining marks and emoji sequences remain
/// intact, or at Unicode word boundaries while `keys.word` is held. Control
/// characters in `typed` are ignored.
///
/// A read-only field still navigates and selects; what `policy` refuses is
/// every change to the value, so deletions and typed characters fall away and
/// the caret stays where the navigation left it.
pub fn apply_text_edit(
    text: &str,
    selection: TextSelection,
    typed: &str,
    keys: TextEditKeys,
    policy: TextFieldPolicy,
) -> (String, TextSelection) {
    let original = (text.to_owned(), selection.clamped(text));
    let mut text = text.to_owned();
    let mut selection = selection.clamped(&text);

    if keys.home {
        let at = if policy.multiline && !keys.word {
            line_start(&text, selection.caret())
        } else {
            0
        };
        selection.place(at, TextAffinity::Downstream, keys.extend);
    }
    if keys.end {
        let at = if policy.multiline && !keys.word {
            line_end(&text, selection.caret())
        } else {
            text.len()
        };
        selection.place(at, TextAffinity::Downstream, keys.extend);
    }
    if policy.multiline && (keys.up || keys.down) {
        selection.place(
            vertical_offset(&text, selection.caret(), keys.down),
            TextAffinity::Downstream,
            keys.extend,
        );
    }
    if keys.left {
        // A plain arrow collapses a range to the edge it points at rather than
        // moving past it, because there the collapse *is* the movement. A word
        // key was asked for a word, so it always steps one from the caret.
        let offset = if keys.word {
            previous_word_start(&text, selection.caret())
        } else if selection.is_empty() || keys.extend {
            previous_grapheme_boundary(&text, selection.caret())
        } else {
            selection.range().start
        };
        selection.place(offset, TextAffinity::Downstream, keys.extend);
    }
    if keys.right {
        let offset = if keys.word {
            next_word_end(&text, selection.caret())
        } else if selection.is_empty() || keys.extend {
            next_grapheme_boundary(&text, selection.caret())
        } else {
            selection.range().end
        };
        selection.place(offset, TextAffinity::Downstream, keys.extend);
    }
    if keys.backspace && !policy.read_only {
        // A selected range is what the key deletes, word modifier or not: the
        // user already said how much.
        let range = if !selection.is_empty() {
            selection.range()
        } else if keys.word {
            previous_word_start(&text, selection.caret())..selection.caret()
        } else {
            previous_grapheme_boundary(&text, selection.caret())..selection.caret()
        };
        selection = delete_range(&mut text, range);
    }
    if keys.delete && !policy.read_only {
        let range = if !selection.is_empty() {
            selection.range()
        } else if keys.word {
            selection.caret()..next_word_end(&text, selection.caret())
        } else {
            selection.caret()..next_grapheme_boundary(&text, selection.caret())
        };
        selection = delete_range(&mut text, range);
    }

    let accepted = accepted_input(typed, policy.multiline, false);
    let committed = fitting(&text, selection.range(), &accepted, policy.max_length);
    if !committed.is_empty() && !policy.read_only {
        let range = selection.range();
        text.replace_range(range.clone(), committed);
        selection = TextSelection::collapsed(range.start + committed.len());
    }

    if !policy.filter.accepts(&text) {
        original
    } else {
        (text, selection)
    }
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
#[path = "tests/editing/mod.rs"]
mod tests;
