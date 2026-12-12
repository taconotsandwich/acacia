use acacia_ui_style::{Direction, UnicodeBidi};
use swash::text::{BidiClass, Codepoint};

use crate::prepared_text::{PreparedText, PreparedTextBuilder};

/// U+200E LEFT-TO-RIGHT MARK: a strong left-to-right character with no width.
const LEFT_TO_RIGHT_MARK: char = '\u{200e}';
/// U+200F RIGHT-TO-LEFT MARK: its right-to-left counterpart.
const RIGHT_TO_LEFT_MARK: char = '\u{200f}';

/// The direction the first strong character of `text` gives it, by the
/// Unicode bidirectional algorithm's rules P2 and P3: the first character of
/// class L, R or AL that no isolate encloses. `None` when there is none.
///
/// This is how an element with `dir="auto"` finds its direction in its text
/// (HTML "auto directionality").
pub fn first_strong_direction(text: &str) -> Option<Direction> {
    let mut isolates = 0usize;
    for character in text.chars() {
        match character.bidi_class() {
            BidiClass::LRI | BidiClass::RLI | BidiClass::FSI => isolates += 1,
            BidiClass::PDI => isolates = isolates.saturating_sub(1),
            BidiClass::L if isolates == 0 => return Some(Direction::Ltr),
            BidiClass::R | BidiClass::AL if isolates == 0 => return Some(Direction::Rtl),
            _ => {}
        }
    }
    None
}

/// Whether `character` is one of the synthetic bidirectional marks or controls
/// inserted during preparation.
pub(crate) fn is_direction_mark(character: char) -> bool {
    matches!(
        character,
        LEFT_TO_RIGHT_MARK
            | RIGHT_TO_LEFT_MARK
            | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}'
    )
}

/// `text` with a direction mark at the head of every paragraph it opens, or
/// `None` when the text already lays out in the direction asked for.
///
/// Cosmic Text reads the base direction of each line it shapes from the line
/// itself and offers no way to state one, so an authored direction is written
/// into the text the way a document writes it: a strong invisible character at
/// the head of the paragraph, which the bidirectional algorithm takes as the
/// first strong character it looks for. The mark stands for no source bytes, so
/// nothing that reports a position back to authoring moves, and its glyph is
/// dropped where the shape is collected.
///
/// `lead` says whether this text opens a paragraph of its own. It is false for
/// every span of a rich text but the first, because those continue the
/// paragraph an earlier span opened; a paragraph that opens inside a span is
/// marked after the line ending that opens it, wherever that falls.
pub(crate) fn directed_text(text: &PreparedText, direction: Direction, lead: bool) -> Option<PreparedText> {
    let mark = match direction {
        Direction::Ltr => LEFT_TO_RIGHT_MARK,
        Direction::Rtl => RIGHT_TO_LEFT_MARK,
    };
    if text.is_empty() {
        return None;
    }

    let mut encoded = [0u8; 4];
    let mark = &*mark.encode_utf8(&mut encoded);
    let prepared = text.as_str();
    let mut builder = PreparedTextBuilder::new(text.source());
    let mut pending = lead;
    // The runs are rebuilt one by one rather than as one piece per paragraph:
    // a run is the unit the source mapping is defined in, so keeping them
    // whole keeps every offset inside them resolving as it did.
    for run in text.runs() {
        if run.prepared.is_empty() {
            builder.push(run.source.clone(), "");
            continue;
        }
        let mut start = run.prepared.start;
        while start < run.prepared.end {
            if pending {
                let at = text.source_offset(start);
                builder.push(at..at, mark);
            }
            let rest = &prepared[start..run.prepared.end];
            let end = match rest.find('\n') {
                Some(offset) => start + offset + 1,
                None => run.prepared.end,
            };
            builder.push(text.source_range(start..end), &prepared[start..end]);
            // A piece ends where a line ending does, so this both clears the
            // mark just written and asks for the next paragraph's.
            pending = prepared[start..end].ends_with('\n');
            start = end;
        }
    }
    if pending {
        let at = text.source_offset(prepared.len());
        builder.push(at..at, mark);
    }
    Some(builder.finish())
}

/// Wrap `text` in synthetic Unicode bidirectional isolate/embedding/override
/// control characters matching CSS `unicode-bidi` and `direction`.
pub(crate) fn wrap_unicode_bidi(
    text: &PreparedText,
    direction: Direction,
    unicode_bidi: UnicodeBidi,
) -> Option<PreparedText> {
    if text.is_empty() || unicode_bidi == UnicodeBidi::Normal {
        return None;
    }
    if unicode_bidi == UnicodeBidi::Plaintext {
        return Some(wrap_paragraphs_with(text, "\u{2068}", "\u{2069}"));
    }
    let (prefix, suffix) = match unicode_bidi {
        UnicodeBidi::Normal | UnicodeBidi::Plaintext => unreachable!(),
        UnicodeBidi::Embed => (
            match direction {
                Direction::Rtl => "\u{202b}",
                Direction::Ltr => "\u{202a}",
            },
            "\u{202c}",
        ),
        UnicodeBidi::Isolate => (
            match direction {
                Direction::Rtl => "\u{2067}",
                Direction::Ltr => "\u{2066}",
            },
            "\u{2069}",
        ),
        UnicodeBidi::BidiOverride => (
            match direction {
                Direction::Rtl => "\u{202e}",
                Direction::Ltr => "\u{202d}",
            },
            "\u{202c}",
        ),
        UnicodeBidi::IsolateOverride => (
            match direction {
                Direction::Rtl => "\u{2067}\u{202e}",
                Direction::Ltr => "\u{2066}\u{202d}",
            },
            "\u{202c}\u{2069}",
        ),
    };
    Some(wrap_whole(text, prefix, suffix))
}

fn wrap_whole(text: &PreparedText, prefix: &str, suffix: &str) -> PreparedText {
    let mut builder = PreparedTextBuilder::new(text.source());
    let start_src = text.source_offset(0);
    builder.push(start_src..start_src, prefix);
    let prepared = text.as_str();
    for run in text.runs() {
        builder.push(run.source.clone(), &prepared[run.prepared.clone()]);
    }
    let end_src = text.source_offset(prepared.len());
    builder.push(end_src..end_src, suffix);
    builder.finish()
}

fn wrap_paragraphs_with(text: &PreparedText, prefix: &str, suffix: &str) -> PreparedText {
    let prepared = text.as_str();
    let mut builder = PreparedTextBuilder::new(text.source());
    let mut open = true;
    let start_src = text.source_offset(0);
    builder.push(start_src..start_src, prefix);
    for run in text.runs() {
        if run.prepared.is_empty() {
            builder.push(run.source.clone(), "");
            continue;
        }
        let mut cursor = run.prepared.start;
        while cursor < run.prepared.end {
            if !open {
                let at = text.source_offset(cursor);
                builder.push(at..at, prefix);
                open = true;
            }
            let slice = &prepared[cursor..run.prepared.end];
            if let Some(nl) = slice.find('\n') {
                let nl_pos = cursor + nl;
                if cursor < nl_pos {
                    builder.push(text.source_range(cursor..nl_pos), &prepared[cursor..nl_pos]);
                }
                let at_nl = text.source_offset(nl_pos);
                builder.push(at_nl..at_nl, suffix);
                builder.push(text.source_range(nl_pos..nl_pos + 1), "\n");
                open = false;
                cursor = nl_pos + 1;
            } else {
                builder.push(text.source_range(cursor..run.prepared.end), slice);
                cursor = run.prepared.end;
            }
        }
    }
    if open {
        let end_src = text.source_offset(prepared.len());
        builder.push(end_src..end_src, suffix);
    }
    builder.finish()
}

#[cfg(test)]
#[path = "tests/direction/mod.rs"]
mod tests;
