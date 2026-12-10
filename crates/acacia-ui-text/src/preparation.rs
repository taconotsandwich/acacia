use crate::prepared_text::{PreparedText, PreparedTextBuilder};
use crate::transform::TextCase;
use acacia_ui_style::{TextTransform, WhiteSpace};

/// One text fragment entering an inline formatting context, with the
/// `white-space` mode, `text-transform` and content language computed for the
/// element that owns it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InlineFragment<'a> {
    pub text: &'a str,
    pub white_space: WhiteSpace,
    pub text_transform: TextTransform,
    /// The `lang` the text is written in, or `None` when it is unknown. It
    /// tailors the case mapping `text-transform` applies.
    pub language: Option<&'a str>,
}

impl<'a> InlineFragment<'a> {
    /// A fragment prepared under the initial `white-space` and
    /// `text-transform` values, in no stated language.
    pub fn normal(text: &'a str) -> Self {
        Self {
            text,
            white_space: WhiteSpace::Normal,
            text_transform: TextTransform::None,
            language: None,
        }
    }
}

/// How an inline formatting context prepares one run of adjacent text
/// fragments.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InlinePreparation {
    /// Content already sits on the current line, so a leading white-space run
    /// collapses to a separating space instead of being dropped.
    pub starts_after_content: bool,
    /// An inline box follows the text on the same line, so a trailing
    /// white-space run keeps one collapsed space.
    pub preserve_trailing_space: bool,
}

/// Prepare `fragments` the way an inline formatting context does, returning one
/// [`PreparedText`] per fragment.
///
/// Each fragment collapses under its own `white-space` mode: modes that
/// preserve spaces copy white space through verbatim, modes that preserve
/// breaks turn a segment break into a `\n` the shaper honours, and the
/// remaining white space collapses to single spaces. What survives that is
/// then case mapped by the fragment's own `text-transform`, which is the only
/// preparation stage that can change a piece's length.
///
/// Collapse state carries across fragment boundaries, so white space that
/// straddles two fragments still produces exactly one separating space. That
/// space is emitted into the fragment that authored the white space, which is
/// what lets every prepared byte map back to source bytes of its own node.
pub fn prepare_inline_fragments(fragments: &[InlineFragment<'_>], options: InlinePreparation) -> Vec<PreparedText> {
    let mut builders: Vec<PreparedTextBuilder> = fragments
        .iter()
        .map(|fragment| PreparedTextBuilder::new(fragment.text))
        .collect();
    let cases: Vec<TextCase> = fragments
        .iter()
        .map(|fragment| TextCase::resolve(fragment.text, fragment.text_transform, fragment.language))
        .collect();
    let mut state = CollapseState {
        emitted: options.starts_after_content,
        pending: None,
    };

    for (index, fragment) in fragments.iter().enumerate() {
        let mut characters = fragment.text.char_indices().peekable();
        while let Some((offset, character)) = characters.next() {
            let mut end = offset + character.len_utf8();
            if fragment.white_space.preserves_breaks() && is_segment_break(character) {
                // A CRLF pair is one break; both source bytes map to the single
                // prepared newline.
                if character == '\r' && characters.peek().map(|(_, next)| *next) == Some('\n') {
                    let (next_offset, next) = characters.next().expect("peeked");
                    end = next_offset + next.len_utf8();
                }
                state.pending = None;
                builders[index].push(offset..end, "\n");
                // White space right after a forced break collapses away, the
                // same as white space at the start of the context.
                state.emitted = false;
                continue;
            }
            if fragment.white_space.preserves_spaces() {
                state.flush(&mut builders);
                push_transformed(&mut builders[index], &cases[index], fragment.text, offset..end);
                state.emitted = true;
                continue;
            }
            if is_collapsible_space(character) {
                state.hold(index, offset..end);
                continue;
            }
            state.flush(&mut builders);
            push_transformed(&mut builders[index], &cases[index], fragment.text, offset..end);
            state.emitted = true;
        }
    }

    if let Some((owner, range)) = state.pending
        && state.emitted
        && options.preserve_trailing_space
    {
        builders[owner].push(range, " ");
    }

    builders.into_iter().map(PreparedTextBuilder::finish).collect()
}

/// Emit the source character at `source` in the case `case` renders it in.
///
/// A character the transform leaves alone is pushed as its own source bytes, so
/// untransformed text still maps byte for byte. One the transform rewrites is
/// pushed as the whole piece it became, however many characters that is, and
/// stands for the source character it was mapped from.
fn push_transformed(builder: &mut PreparedTextBuilder, case: &TextCase, text: &str, source: std::ops::Range<usize>) {
    let character = text[source.clone()]
        .chars()
        .next()
        .expect("a source range covers exactly one character");
    match case.character(source.start, character) {
        Some(mapped) => builder.push(source, &mapped),
        None => builder.push(source.clone(), &text[source]),
    }
}

/// The white-space collapsing that carries across fragment boundaries.
struct CollapseState {
    /// Whether non-collapsible content precedes the current position, which is
    /// what decides if a pending white-space run is worth a space at all.
    emitted: bool,
    /// The white-space run waiting to collapse into a single space, as the
    /// fragment that authored it plus the source bytes it spans there.
    pending: Option<(usize, std::ops::Range<usize>)>,
}

impl CollapseState {
    fn hold(&mut self, index: usize, range: std::ops::Range<usize>) {
        match self.pending.as_mut() {
            Some((owner, held)) if *owner == index && held.end == range.start => {
                held.end = range.end;
            }
            _ => self.pending = Some((index, range)),
        }
    }

    fn flush(&mut self, builders: &mut [PreparedTextBuilder]) {
        if let Some((owner, range)) = self.pending.take()
            && self.emitted
        {
            builders[owner].push(range, " ");
        }
    }
}

/// The CSS segment breaks: the characters a preserving mode turns into a
/// forced line break.
fn is_segment_break(character: char) -> bool {
    matches!(character, '\n' | '\r')
}

/// The white space a collapsing `white-space` mode collapses: spaces, tabs and
/// segment breaks.
///
/// Unicode has many more space characters, but CSS collapses none of them. The
/// no-break space above all is ordinary content: it survives preparation with
/// its own source bytes, offers no line break, and still takes word spacing as
/// the separator it is.
fn is_collapsible_space(character: char) -> bool {
    matches!(character, ' ' | '\t') || is_segment_break(character)
}

#[cfg(test)]
#[path = "tests/preparation/mod.rs"]
mod tests;
