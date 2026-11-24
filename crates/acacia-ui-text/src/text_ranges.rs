//! Runs of a text a script put a class of their own on, as a syntax colour or
//! a spelling mark is.
//!
//! A range only changes what can change inside a line, so its text shapes in
//! the same buffer as the rest: the weight is a shaping attribute, and the
//! colour and the decoration are read back at paint time from the metadata
//! every glyph and decoration run of the range carries.

use std::ops::Range;

use acacia_ui_style::RangeClass;
use cosmic_text::{Attrs, AttrsList, Buffer, Weight};

use crate::prepared_text::PreparedText;

/// A run of source text drawn in what a range class says. The ranges a text
/// shapes with are sorted and do not overlap.
#[derive(Debug, Clone, PartialEq)]
pub struct ClassedRange {
    /// The source bytes the class covers.
    pub source: Range<usize>,
    pub class: RangeClass,
}

/// The pieces `text` splits into at the edges of `ranges`, in prepared bytes,
/// each with the metadata its glyphs carry: zero for text no range covers and
/// `i + 1` for the text of `ranges[i]`.
///
/// A range is stored against the text it was put on, which may since have
/// changed under it, so an edge past the end or inside a character is clamped
/// to the text rather than trusted.
pub(crate) fn segments(text: &PreparedText, ranges: &[ClassedRange]) -> Vec<(Range<usize>, usize)> {
    let prepared = |source: usize| text.prepared_offset(text.source().floor_char_boundary(source));
    let mut out = Vec::with_capacity(ranges.len() * 2 + 1);
    let mut cursor = 0;
    for (index, range) in ranges.iter().enumerate() {
        let start = prepared(range.source.start).max(cursor);
        let end = prepared(range.source.end).max(start);
        if cursor < start {
            out.push((cursor..start, 0));
        }
        if start < end {
            out.push((start..end, index + 1));
        }
        cursor = end;
    }
    // An empty text is still one piece, so it shapes the one empty line an
    // empty text has.
    let len = text.as_str().len();
    if cursor < len || out.is_empty() {
        out.push((cursor..len, 0));
    }
    out
}

/// The attributes the piece with `metadata` shapes under: `base`, or `base`
/// marked with the range it belongs to and in that range's weight.
pub(crate) fn attrs<'a>(base: &Attrs<'a>, ranges: &[ClassedRange], metadata: usize) -> Attrs<'a> {
    let Some(range) = metadata.checked_sub(1).and_then(|index| ranges.get(index)) else {
        return base.clone();
    };
    let attrs = base.clone().metadata(metadata);
    match range.class.font_weight {
        Some(weight) => attrs.weight(Weight(weight)),
        None => attrs,
    }
}

/// Put `spans`, which concatenate to the text already in `buffer`, on the
/// lines the buffer split that text into.
///
/// The buffer's rich text path would take the spans directly, but it reads
/// line endings differently from the plain one and drops the blank line a
/// trailing line ending opens, which is where a text field puts its caret
/// after a newline. So the text goes in plain and each line takes the part of
/// the spans that falls on it.
pub(crate) fn set_line_spans(
    buffer: &mut Buffer,
    spans: &[(&str, Attrs<'_>)],
    uniform: &Attrs<'_>,
) {
    let mut offset = 0;
    let mut spans = spans
        .iter()
        .map(|(text, attrs)| {
            let range = offset..offset + text.len();
            offset = range.end;
            (range, attrs)
        })
        .peekable();
    let mut line_start = 0;
    for line in &mut buffer.lines {
        let line_end = line_start + line.text().len();
        let mut list = AttrsList::new(uniform);
        while let Some((range, attrs)) = spans.peek() {
            if range.start >= line_end {
                break;
            }
            let start = range.start.max(line_start);
            let end = range.end.min(line_end);
            if start < end && *attrs != uniform {
                list.add_span(start - line_start..end - line_start, attrs);
            }
            if range.end > line_end {
                break;
            }
            spans.next();
        }
        line.set_attrs_list(list);
        line_start = line_end + line.ending().as_str().len();
    }
}
