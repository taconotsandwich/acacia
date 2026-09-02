use crate::prepared_text::{PreparedText, PreparedTextBuilder};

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

/// Collapse the white space of `sources` the way an inline formatting context
/// does, returning one [`PreparedText`] per fragment.
///
/// Collapse state carries across fragment boundaries, so white space that
/// straddles two fragments still produces exactly one separating space. That
/// space is emitted into the fragment that authored the white space, which is
/// what lets every prepared byte map back to source bytes of its own node.
pub fn prepare_inline_fragments(sources: &[&str], options: InlinePreparation) -> Vec<PreparedText> {
    let mut builders: Vec<PreparedTextBuilder> = sources
        .iter()
        .map(|source| PreparedTextBuilder::new(source))
        .collect();
    let mut emitted = options.starts_after_content;
    // The white-space run waiting to collapse into a single space, as the
    // fragment that authored it plus the source bytes it spans there.
    let mut pending: Option<(usize, std::ops::Range<usize>)> = None;

    for (index, source) in sources.iter().enumerate() {
        for (offset, character) in source.char_indices() {
            let end = offset + character.len_utf8();
            if character.is_whitespace() {
                match pending.as_mut() {
                    Some((owner, range)) if *owner == index && range.end == offset => {
                        range.end = end;
                    }
                    _ => pending = Some((index, offset..end)),
                }
                continue;
            }
            if let Some((owner, range)) = pending.take() {
                if emitted {
                    builders[owner].push(range, " ");
                }
            }
            builders[index].push(offset..end, &source[offset..end]);
            emitted = true;
        }
    }

    if let Some((owner, range)) = pending {
        if emitted && options.preserve_trailing_space {
            builders[owner].push(range, " ");
        }
    }

    builders
        .into_iter()
        .map(PreparedTextBuilder::finish)
        .collect()
}

#[cfg(test)]
#[path = "tests/preparation/mod.rs"]
mod tests;
