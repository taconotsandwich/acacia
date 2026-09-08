use crate::prepared_text::{PreparedText, PreparedTextBuilder};

/// The base direction the paragraphs of one text are laid out in.
///
/// This is the shaper's vocabulary for CSS `direction`. `Auto` is what the
/// shaper does with untagged text: it reads the base direction of every
/// paragraph from the first strong character in it, which is the Unicode
/// bidirectional algorithm's own rule.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Direction {
    /// The direction each paragraph states for itself.
    #[default]
    Auto,
    /// Left to right, whatever the text states.
    Ltr,
    /// Right to left, whatever the text states.
    Rtl,
}

/// U+200E LEFT-TO-RIGHT MARK: a strong left-to-right character with no width.
const LEFT_TO_RIGHT_MARK: char = '\u{200e}';
/// U+200F RIGHT-TO-LEFT MARK: its right-to-left counterpart.
const RIGHT_TO_LEFT_MARK: char = '\u{200f}';

/// Whether `character` is one of the marks [`directed_text`] writes.
pub(crate) fn is_direction_mark(character: char) -> bool {
    matches!(character, LEFT_TO_RIGHT_MARK | RIGHT_TO_LEFT_MARK)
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
pub(crate) fn directed_text(
    text: &PreparedText,
    direction: Direction,
    lead: bool,
) -> Option<PreparedText> {
    let mark = match direction {
        Direction::Auto => return None,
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

#[cfg(test)]
#[path = "tests/direction/mod.rs"]
mod tests;
