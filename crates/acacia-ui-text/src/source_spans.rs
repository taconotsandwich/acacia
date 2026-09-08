use std::borrow::Cow;
use std::ops::Range;

use cosmic_text::Buffer;

use crate::prepared_text::PreparedText;

/// The prepared texts one shaping call handed to the buffer, addressed by their
/// byte ranges in the concatenated buffer text.
///
/// The shaper reports cluster offsets per buffer line and relative to the whole
/// concatenation, while every consumer wants source offsets inside the fragment
/// that authored the text. This resolves one into the other.
pub(crate) struct SourceSpans<'a> {
    text: Cow<'a, str>,
    spans: Vec<Span<'a>>,
}

struct Span<'a> {
    start: usize,
    end: usize,
    prepared: &'a PreparedText,
}

/// A shaping cluster resolved back to the fragment it came from.
pub(crate) struct SourceCluster<'a> {
    pub(crate) range: Range<usize>,
    prepared: Option<&'a PreparedText>,
}

impl<'a> SourceCluster<'a> {
    /// The authored text of this cluster, or `None` when the cluster covers no
    /// source bytes because preparation inserted it.
    pub(crate) fn text(&self) -> Option<&'a str> {
        self.prepared?
            .source()
            .get(self.range.clone())
            .filter(|text| !text.is_empty())
    }
}

impl<'a> SourceSpans<'a> {
    pub(crate) fn single(prepared: &'a PreparedText) -> Self {
        Self {
            text: Cow::Borrowed(prepared.as_str()),
            spans: vec![Span {
                start: 0,
                end: prepared.as_str().len(),
                prepared,
            }],
        }
    }

    pub(crate) fn concatenated(spans: impl IntoIterator<Item = &'a PreparedText>) -> Self {
        let mut text = String::new();
        let spans = spans
            .into_iter()
            .map(|prepared| {
                let start = text.len();
                text.push_str(prepared.as_str());
                Span {
                    start,
                    end: text.len(),
                    prepared,
                }
            })
            .collect();
        Self {
            text: Cow::Owned(text),
            spans,
        }
    }

    /// Byte offset of each buffer line within the concatenated prepared text.
    ///
    /// The buffer owns copies of the line texts rather than slices of the input
    /// and it normalizes line endings, so the offsets are recovered by walking
    /// the prepared text for each line in order instead of by adding up line
    /// and separator lengths.
    pub(crate) fn buffer_line_starts(&self, buffer: &Buffer) -> Vec<usize> {
        let mut starts = Vec::with_capacity(buffer.lines.len());
        let mut cursor = 0;
        for line in &buffer.lines {
            let text = line.text();
            let start = self.text[cursor..]
                .find(text)
                .map_or(cursor, |offset| cursor + offset);
            starts.push(start);
            cursor = (start + text.len()).min(self.text.len());
        }
        starts
    }

    /// Resolve a cluster's byte range in the concatenated prepared text into
    /// the source range of the fragment that authored it.
    pub(crate) fn resolve(&self, prepared: Range<usize>) -> SourceCluster<'a> {
        let index = self
            .spans
            .partition_point(|span| span.end <= prepared.start);
        let Some(span) = self.spans.get(index) else {
            return SourceCluster {
                range: 0..0,
                prepared: None,
            };
        };
        let start = prepared.start.saturating_sub(span.start);
        let end = prepared.end.clamp(prepared.start, span.end) - span.start;
        SourceCluster {
            range: span.prepared.source_range(start..end),
            prepared: Some(span.prepared),
        }
    }
}

#[cfg(test)]
#[path = "tests/source_spans/mod.rs"]
mod tests;
