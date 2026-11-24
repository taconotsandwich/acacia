use std::ops::Range;

use super::TextSelection;

/// What a field lets an edit or a clipboard exchange do to it.
///
/// These are the field's own terms, not the platform's: a refusal here is the
/// field saying no, never the clipboard being unavailable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextFieldPolicy {
    /// The value cannot be changed. The caret still moves, the text can still
    /// be selected, and a copy still hands it over -- read-only is not
    /// unreadable.
    pub read_only: bool,
    /// The value is a secret and never leaves the field. A secret can still be
    /// replaced by a paste; what is refused is handing the old one out.
    pub secret: bool,
    /// Preserve line breaks and navigate between lines.
    pub multiline: bool,
    /// Which drafts may replace the value through typing, IME or clipboard input.
    pub filter: TextInputFilter,
    /// The most characters typing, IME or clipboard input may leave the value
    /// holding, or `None` for no limit. Input past it is cut after the last
    /// whole cluster that fits. A value written some other way is never cut,
    /// and one already past the limit can still be shortened.
    pub max_length: Option<usize>,
}

/// Character restrictions applied to a complete proposed text draft.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextInputFilter {
    /// Accept ordinary text.
    #[default]
    Unrestricted,
    /// Accept finite decimal numbers and incomplete numeric drafts.
    Decimal,
    /// Accept ASCII digits, including an empty draft while editing.
    Digits,
}

impl TextInputFilter {
    /// Whether the entire draft is allowed. A rejected edit changes nothing.
    pub fn accepts(self, text: &str) -> bool {
        match self {
            Self::Unrestricted => true,
            Self::Decimal => super::numeric_draft(text),
            Self::Digits => text.bytes().all(|byte| byte.is_ascii_digit()),
        }
    }
}

/// One clipboard exchange asked of a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardAction<'a> {
    /// Hand the selected text over, changing nothing.
    Copy,
    /// Hand the selected text over and remove it.
    Cut,
    /// Replace the selection with what the platform answered with.
    Paste(&'a str),
}

/// What one clipboard exchange did to a field.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClipboardEdit {
    /// Text to put on the platform clipboard, or `None` when the field handed
    /// nothing over.
    pub copied: Option<String>,
    /// The value and selection the field is left with, or `None` when the
    /// exchange changed neither.
    pub edited: Option<(String, TextSelection)>,
}

/// Apply one clipboard exchange to `(text, selection)` under `policy`.
///
/// A refusal is whole: a cut a field will not let go of its text for hands
/// nothing over *and* removes nothing, so the clipboard and the field never
/// disagree about what happened. Copying or cutting nothing is a refusal of the
/// same kind -- an empty selection puts nothing on the clipboard rather than
/// clearing what is already there.
pub fn apply_clipboard_action(
    text: &str,
    selection: TextSelection,
    policy: TextFieldPolicy,
    action: ClipboardAction<'_>,
) -> ClipboardEdit {
    let range = selection.clamped(text).range();
    match action {
        ClipboardAction::Copy => ClipboardEdit {
            copied: handed_over(text, &range, policy),
            edited: None,
        },
        ClipboardAction::Cut => {
            let copied = handed_over(text, &range, policy).filter(|_| !policy.read_only);
            let Some(copied) = copied else {
                return ClipboardEdit::default();
            };
            let mut edited = text.to_owned();
            edited.replace_range(range.clone(), "");
            if !policy.filter.accepts(&edited) {
                return ClipboardEdit::default();
            }
            ClipboardEdit {
                copied: Some(copied),
                edited: Some((edited, TextSelection::collapsed(range.start))),
            }
        }
        ClipboardAction::Paste(pasted) => {
            let accepted = super::accepted_input(pasted, policy.multiline, true);
            let accepted = super::fitting(text, range.clone(), &accepted, policy.max_length);
            if policy.read_only || accepted.is_empty() {
                return ClipboardEdit::default();
            }
            let mut edited = text.to_owned();
            edited.replace_range(range.clone(), accepted);
            if !policy.filter.accepts(&edited) {
                return ClipboardEdit::default();
            }
            ClipboardEdit {
                copied: None,
                edited: Some((
                    edited,
                    TextSelection::collapsed(range.start + accepted.len()),
                )),
            }
        }
    }
}

/// What a single-line field accepts from a paste.
///
/// A line break becomes one space: dropping it would glue the words on either
/// side together, which says something the pasted text did not, while a field
/// that holds one line cannot keep the break itself. A `\r\n` pair is one
/// break, and the remaining control characters carry no glyph and are dropped
/// the way typed ones are.
pub fn accepted_paste(pasted: &str) -> String {
    let mut accepted = String::with_capacity(pasted.len());
    let mut skip_newline = false;
    for character in pasted.chars() {
        let was_carriage_return = std::mem::take(&mut skip_newline);
        match character {
            '\n' if was_carriage_return => {}
            '\r' | '\n' | '\u{0b}' | '\u{0c}' | '\u{85}' | '\u{2028}' | '\u{2029}' | '\t' => {
                skip_newline = character == '\r';
                accepted.push(' ');
            }
            control if control.is_control() => {}
            character => accepted.push(character),
        }
    }
    accepted
}

/// The text a copy or a cut hands over: `None` when nothing is selected, or
/// when the field keeps a secret.
fn handed_over(text: &str, range: &Range<usize>, policy: TextFieldPolicy) -> Option<String> {
    if policy.secret || range.is_empty() {
        return None;
    }
    Some(text[range.clone()].to_owned())
}
