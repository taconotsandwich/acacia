use acacia_ui_style::{OverflowWrap, WhiteSpace, WordBreak};
use unicode_linebreak::{BreakClass, BreakOpportunity, break_property, linebreaks};
use unicode_segmentation::UnicodeSegmentation;

use crate::prepared_text::{PreparedText, PreparedTextBuilder};

/// U+2060 WORD JOINER: a zero-width character whose only effect is to forbid a
/// line break on either side of it.
const WORD_JOINER: &str = "\u{2060}";

/// Where a line may be broken when the text does not fit the available width.
///
/// This is the shaper's own vocabulary. The CSS properties that decide it,
/// `white-space`, `overflow-wrap` and `word-break`, resolve into one of these
/// plus the `keep_all` tailoring below before shaping starts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LineBreaks {
    /// Never break: the text overflows its width on a single line.
    None,
    /// Break only where Unicode offers an opportunity, which is what
    /// `overflow-wrap: normal` with `word-break: normal` asks for. A word longer
    /// than the line overflows rather than being cut.
    #[default]
    Opportunities,
    /// Break where Unicode offers an opportunity, and inside a word that cannot
    /// fit a line on its own. This is `overflow-wrap: break-word` and
    /// `overflow-wrap: anywhere`.
    OpportunitiesOrClusters,
    /// Break between any two shaped clusters. This is `word-break: break-all`.
    Clusters,
}

/// The break policy one text shapes under: where breaks are allowed, and
/// whether the opportunities inside a word are suppressed first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct BreakPolicy {
    pub breaks: LineBreaks,
    /// `word-break: keep-all`, which suppresses the opportunities Unicode offers
    /// between letters of the same word. Scripts written without spaces break
    /// between any two characters by default; this is what stops them.
    pub keep_all: bool,
}

impl BreakPolicy {
    /// The policy the three CSS properties that decide line breaking add up to.
    ///
    /// `white-space` says whether lines break at all, `word-break` says how
    /// breaking works inside a word, and `overflow-wrap` says whether a word
    /// that cannot fit may be broken anyway. They are resolved together because
    /// they overlap: `word-break: break-all` already breaks between clusters,
    /// so it leaves `overflow-wrap` nothing to add.
    pub fn resolve(white_space: WhiteSpace, overflow_wrap: OverflowWrap, word_break: WordBreak) -> Self {
        if !white_space.wraps() {
            // Nothing breaks to fit a width, so no policy over where it would
            // break applies.
            return Self {
                breaks: LineBreaks::None,
                keep_all: false,
            };
        }
        if word_break == WordBreak::BreakAll {
            return Self {
                breaks: LineBreaks::Clusters,
                keep_all: false,
            };
        }
        Self {
            breaks: match overflow_wrap {
                OverflowWrap::Normal => LineBreaks::Opportunities,
                // Both keywords break inside a word only when the word cannot
                // fit a line of its own.
                OverflowWrap::BreakWord | OverflowWrap::Anywhere => LineBreaks::OpportunitiesOrClusters,
            },
            keep_all: word_break == WordBreak::KeepAll,
        }
    }
}

/// Re-prepare `text` with a word joiner at every break opportunity
/// `word-break: keep-all` suppresses, or return `None` when there is nothing to
/// suppress.
///
/// Cosmic Text takes its opportunities straight from `unicode-linebreak` and
/// offers no way to tailor them, so the tailoring is stated in the one
/// vocabulary the breaker does read: a word joiner forbids a break on both
/// sides of itself (UAX #14 rule LB11). Computing the opportunities here with
/// the same crate and the same pinned version the breaker uses is what keeps
/// the two agreeing about where they are.
///
/// The joiner is prepared text standing for no source bytes, which
/// [`PreparedText`] already models, so every offset still resolves and the
/// glyph it shapes to is dropped again after shaping.
pub(crate) fn suppress_word_opportunities(text: &PreparedText) -> Option<PreparedText> {
    let prepared = text.as_str();
    let suppressed: Vec<usize> = linebreaks(prepared)
        .filter(|(offset, kind)| *kind == BreakOpportunity::Allowed && is_inside_a_word(prepared, *offset))
        .map(|(offset, _)| offset)
        .collect();
    insert_markers(text, &suppressed, WORD_JOINER)
}

/// Forbid soft line break opportunities inside a `white-space: nowrap | pre`
/// span mixed inside a wrapping paragraph.
pub(crate) fn forbid_breaks(text: &PreparedText) -> Option<PreparedText> {
    let prepared = text.as_str();
    let offsets: Vec<usize> = linebreaks(prepared)
        .filter(|(offset, kind)| *kind == BreakOpportunity::Allowed && !prepared[..*offset].ends_with('\n'))
        .map(|(offset, _)| offset)
        .collect();
    insert_markers(text, &offsets, WORD_JOINER)
}

/// Insert zero-width break opportunities between adjacent non-whitespace
/// graphemes for `word-break: break-all` spans inside a wrapping buffer.
pub(crate) fn allow_cluster_breaks(text: &PreparedText) -> Option<PreparedText> {
    let prepared = text.as_str();
    let mut offsets = Vec::new();
    let mut prev_break_ok = false;
    for (offset, grapheme) in prepared.grapheme_indices(true) {
        let is_newline = grapheme == "\n" || grapheme == "\r\n" || grapheme == "\r";
        let is_synthetic = grapheme.chars().all(|ch| ch == '\u{2060}' || ch == '\u{200b}');
        let is_space = grapheme.chars().all(char::is_whitespace);
        let cur_ok = !is_newline && !is_synthetic && !is_space;
        if offset > 0 && prev_break_ok && cur_ok {
            offsets.push(offset);
        }
        prev_break_ok = cur_ok;
    }
    insert_markers(text, &offsets, "\u{200b}")
}

fn insert_markers(text: &PreparedText, offsets: &[usize], marker: &str) -> Option<PreparedText> {
    if offsets.is_empty() {
        return None;
    }
    let prepared = text.as_str();
    let mut builder = PreparedTextBuilder::new(text.source());
    let mut start = 0;
    for &offset in offsets {
        if start < offset {
            builder.push(text.source_range(start..offset), &prepared[start..offset]);
        }
        // The synthetic marker stands for no source bytes: no caret or
        // selection may land on it.
        let seam = text.source_offset(offset);
        builder.push(seam..seam, marker);
        start = offset;
    }
    if start < prepared.len() {
        builder.push(text.source_range(start..prepared.len()), &prepared[start..]);
    }
    Some(builder.finish())
}

/// Whether the opportunity at `offset` sits between two letters of one word,
/// which is what `keep-all` suppresses.
///
/// CSS Text names the letter classes as NU, AL, AI and ID. The Hangul classes
/// join them here because Korean is what `keep-all` is written for: its
/// syllables carry no class of their own in that list, and leaving them out
/// would suppress nothing in the script the property exists to serve.
fn is_inside_a_word(text: &str, offset: usize) -> bool {
    let before = text[..offset].chars().next_back();
    let after = text[offset..].chars().next();
    match (before, after) {
        (Some(before), Some(after)) => is_letter(before) && is_letter(after),
        _ => false,
    }
}

fn is_letter(character: char) -> bool {
    matches!(
        break_property(character as u32),
        BreakClass::Alphabetic
            | BreakClass::Numeric
            | BreakClass::Ambiguous
            | BreakClass::Ideographic
            | BreakClass::ConditionalJapaneseStarter
            | BreakClass::HangulLvSyllable
            | BreakClass::HangulLvtSyllable
            | BreakClass::HangulLJamo
            | BreakClass::HangulVJamo
            | BreakClass::HangulTJamo
    )
}

/// Whether a shaped character is a joiner this module inserted, which the shaper
/// drops from its output so no consumer sees a cluster the author never wrote.
pub(crate) fn is_word_joiner(character: char) -> bool {
    character == '\u{2060}'
}

#[cfg(test)]
#[path = "tests/line_break/mod.rs"]
mod tests;
