//! Rewriting authored markup by byte span: bytes in, bytes out.
//!
//! This layer knows tags, attributes, quotes, spans and indentation, and
//! nothing beyond them. It does not know which attribute names an element,
//! which tag a document mounts, what a component is, or whether the result
//! means anything -- it is handed an element somebody else located and an edit
//! somebody else decided, and it produces the smallest splice that performs
//! it. Everything outside the touched span survives byte-for-byte.
//!
//! Nothing here consults the compiler, and nothing here judges a document. A
//! rewrite that produces markup the project cannot import is still a
//! successful rewrite; whether the result is a document at all is the
//! compile's judgement, made by the caller on the bytes this hands back. The
//! one piece of HTML shape it needs -- which tags close at their own tag -- is
//! passed in from the engine rather than restated here, so there is no second
//! HTML table in the editor.
//!
//! Every operation takes the original markup and returns a new string, so a
//! failure returns an error and the caller still holds the source it started
//! with: no operation can leave a half-applied edit behind.

use std::ops::Range;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

mod attributes;
mod insertion;
mod scanner;

use attributes::*;
use insertion::*;
use scanner::*;

/// Where a new element sits relative to a target element.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InsertPosition {
    /// Immediately before the target, as a preceding sibling.
    Before,
    /// Immediately after the target, as a following sibling.
    After,
    /// As the last child of the target.
    Into,
}

/// What can go wrong performing a splice, all of it about shape.
#[derive(Debug, thiserror::Error)]
pub(crate) enum RewriteError {
    #[error("failed to scan UI document markup: {0}")]
    Scan(String),
    #[error("could not locate the {span} span of <{tag}>")]
    UnlocatableSpan { tag: String, span: &'static str },
    #[error("'{0}' is not a valid HTML attribute name")]
    InvalidAttributeName(String),
    #[error("the destination lies inside the block being moved")]
    NestedDestination,
}

/// Whether a tag closes at its own tag, as the engine states it.
pub(crate) type VoidTags = fn(&str) -> bool;

/// One located element: the byte spans of the original markup it occupies,
/// plus the attributes it was written with.
#[derive(Debug)]
pub(crate) struct Element {
    tag: String,
    attributes: Vec<(String, String)>,
    /// `<tag ...>` (or `<tag .../>` for the self-closing form).
    open_span: Range<usize>,
    /// Open tag through matching close tag (equals `open_span` when the
    /// element closes at its own tag).
    full_span: Range<usize>,
    /// Content between the open tag's `>` and the closing tag's `<`.
    inner_span: Range<usize>,
    /// True when the element closes at its own tag and holds no content span.
    closed_at_tag: bool,
    holds_elements: bool,
    children: Vec<Element>,
}

impl Element {
    pub(crate) fn tag(&self) -> &str {
        &self.tag
    }

    pub(crate) fn open_tag_end(&self) -> usize {
        self.open_span.end
    }

    /// Whether it holds elements, so replacing its content would delete them.
    pub(crate) fn holds_elements(&self) -> bool {
        self.holds_elements
    }

    /// The value written for `name`, matched without regard to case.
    pub(crate) fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(written, _)| written.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// One attribute as written: where its name and value sit, and how it was
/// quoted.
pub(crate) struct AttrSpan {
    name_range: Range<usize>,
    /// The characters inside the quotes, or the raw unquoted token.
    value_range: Option<Range<usize>>,
    quote: Option<u8>,
    /// `name`, or `name="value"` including the quotes.
    full_range: Range<usize>,
}

/// The elements of one document, located by byte span.
#[derive(Debug)]
pub(crate) struct SourceTree {
    roots: Vec<Element>,
}

impl SourceTree {
    pub(crate) fn elements(&self) -> Vec<&Element> {
        fn collect<'a>(elements: &'a [Element], output: &mut Vec<&'a Element>) {
            for element in elements {
                output.push(element);
                collect(&element.children, output);
            }
        }
        let mut elements = Vec::new();
        collect(&self.roots, &mut elements);
        elements
    }

    /// Locate every element in `source`, closing each tag `is_void` names at
    /// its own tag.
    pub(crate) fn scan(source: &str, is_void: VoidTags) -> Result<Self, RewriteError> {
        Ok(Self {
            roots: scan_elements(source, is_void)?,
        })
    }

    /// The first element in document order writing `value` for `name`.
    pub(crate) fn find_by_attribute(&self, name: &str, value: &str) -> Option<&Element> {
        find(&self.roots, &mut |element| {
            element.attribute(name) == Some(value)
        })
    }

    /// The first element in document order written with `tag`.
    pub(crate) fn find_by_tag(&self, tag: &str) -> Option<&Element> {
        find(&self.roots, &mut |element| {
            element.tag.eq_ignore_ascii_case(tag)
        })
    }

    /// Every value written for `name`, in document order.
    pub(crate) fn attribute_values(&self, name: &str) -> Vec<&str> {
        let mut values = Vec::new();
        collect_attribute_values(&self.roots, name, &mut values);
        values
    }

    /// Rewrite every value written for `name` through `rename`, in document
    /// order. An element writing `name` without a value keeps it: there is no
    /// value span to splice.
    pub(crate) fn rewrite_attribute_values(
        &self,
        source: &str,
        name: &str,
        rename: &mut dyn FnMut(&str) -> String,
    ) -> Result<String, RewriteError> {
        let bytes = source.as_bytes();
        let mut spans = Vec::new();
        collect_attribute_value_spans(&self.roots, source, bytes, name, &mut spans)?;

        let mut edits = Vec::with_capacity(spans.len());
        for (range, quote, value) in spans {
            let replacement = escape_attribute_value(&rename(&value), quote);
            edits.push((range.start, range.end, replacement));
        }
        Ok(apply_disjoint_edits(source, edits))
    }
}

/// Write `value` for `name` on `element`.
///
/// An attribute already written keeps its quote style and has its value span
/// replaced; one that is not there is inserted just before the open tag's `>`.
pub(crate) fn set_attribute(
    source: &str,
    element: &Element,
    name: &str,
    value: &str,
) -> Result<String, RewriteError> {
    if !is_valid_attr_name(name) {
        return Err(RewriteError::InvalidAttributeName(name.to_string()));
    }
    let bytes = source.as_bytes();
    let attrs = scan_attributes(bytes, &element.open_span)?;

    let Some(attr) = written_attribute(&attrs, source, name) else {
        let offset = attribute_insert_offset(bytes, &element.open_span)?;
        let mut result = source.to_string();
        result.insert_str(
            offset,
            &format!(" {name}=\"{}\"", escape_attribute_value(value, b'"')),
        );
        return Ok(result);
    };

    let mut result = source.to_string();
    match (attr.quote, attr.value_range.clone()) {
        (Some(quote), Some(value_range)) => {
            result.replace_range(value_range, &escape_attribute_value(value, quote));
        }
        _ => {
            let written = source[attr.name_range.clone()].to_string();
            result.replace_range(
                attr.full_range.clone(),
                &format!("{written}=\"{}\"", escape_attribute_value(value, b'"')),
            );
        }
    }
    Ok(result)
}

/// Erase `name` from `element`. An attribute that is not there is a no-op
/// returning the source unchanged.
pub(crate) fn remove_attribute(
    source: &str,
    element: &Element,
    name: &str,
) -> Result<String, RewriteError> {
    let bytes = source.as_bytes();
    let attrs = scan_attributes(bytes, &element.open_span)?;
    let Some(attr) = written_attribute(&attrs, source, name) else {
        return Ok(source.to_string());
    };

    // Consume one run of whitespace before the attribute so no double space is
    // left behind between the surviving neighbours.
    let mut start = attr.full_range.start;
    while start > element.open_span.start + 1 && bytes[start - 1].is_ascii_whitespace() {
        start -= 1;
    }
    let mut result = source.to_string();
    result.replace_range(start..attr.full_range.end, "");
    Ok(result)
}

/// Replace everything between `element`'s tags with `text`, escaped.
///
/// An element that closes at its own tag has no content span to replace.
/// Whether replacing content that holds elements is something an author may
/// ask for is not decided here.
pub(crate) fn set_content(
    source: &str,
    element: &Element,
    text: &str,
) -> Result<String, RewriteError> {
    if element.closed_at_tag {
        return Err(RewriteError::UnlocatableSpan {
            tag: element.tag.clone(),
            span: "text",
        });
    }
    let mut result = source.to_string();
    result.replace_range(element.inner_span.clone(), &escape_text(text));
    Ok(result)
}

/// Splice `fragment` in relative to `target`, re-indented to sit where it
/// lands. Everything else stays byte-identical.
pub(crate) fn insert(
    source: &str,
    target: &Element,
    position: InsertPosition,
    fragment: &str,
) -> Result<String, RewriteError> {
    let (offset, text) = build_insertion(source, target, position, fragment)?;
    let mut result = source.to_string();
    result.insert_str(offset, &text);
    Ok(result)
}

/// Cut `element` out, taking its own line's indentation and trailing newline
/// with it when it owns a line.
pub(crate) fn remove(source: &str, element: &Element) -> String {
    let removal = line_removal_range(source.as_bytes(), &element.open_span, element.full_span.end);
    let mut result = source.to_string();
    result.replace_range(removal, "");
    result
}

/// Cut `element` out and splice it back in relative to `target`, re-indenting
/// the moved block only.
///
/// A destination inside the block being moved is refused: the two spans would
/// overlap, and there is no splice that performs it.
pub(crate) fn relocate(
    source: &str,
    element: &Element,
    target: &Element,
    position: InsertPosition,
) -> Result<String, RewriteError> {
    if element.full_span.contains(&target.open_span.start) {
        return Err(RewriteError::NestedDestination);
    }
    let block = block_of(source, element);
    let (insert_at, insert_text) = build_insertion(source, target, position, &block)?;
    let removal = line_removal_range(source.as_bytes(), &element.open_span, element.full_span.end);
    Ok(apply_disjoint_edits(
        source,
        vec![
            (removal.start, removal.end, String::new()),
            (insert_at, insert_at, insert_text),
        ],
    ))
}

/// `element` as a standalone block, re-anchored with its own line's indent so
/// it dedents cleanly before being re-indented wherever it lands next.
pub(crate) fn block_of(source: &str, element: &Element) -> String {
    format!(
        "{}{}",
        line_indent(source, &element.open_span),
        &source[element.open_span.start..element.full_span.end]
    )
}

/// The attribute written as `name`, matched without regard to case.
fn written_attribute<'a>(attrs: &'a [AttrSpan], source: &str, name: &str) -> Option<&'a AttrSpan> {
    attrs
        .iter()
        .find(|attr| source[attr.name_range.clone()].eq_ignore_ascii_case(name))
}

/// The first element in document order `wanted` accepts.
fn find<'a>(nodes: &'a [Element], wanted: &mut dyn FnMut(&Element) -> bool) -> Option<&'a Element> {
    for node in nodes {
        if wanted(node) {
            return Some(node);
        }
        if let Some(found) = find(&node.children, wanted) {
            return Some(found);
        }
    }
    None
}

fn collect_attribute_values<'a>(nodes: &'a [Element], name: &str, out: &mut Vec<&'a str>) {
    for node in nodes {
        if let Some(value) = node.attribute(name) {
            out.push(value);
        }
        collect_attribute_values(&node.children, name, out);
    }
}

/// Pre-order walk collecting, for every element writing `name` with a value,
/// that value's byte range, its quote character, and the value itself.
fn collect_attribute_value_spans(
    nodes: &[Element],
    source: &str,
    bytes: &[u8],
    name: &str,
    out: &mut Vec<(Range<usize>, u8, String)>,
) -> Result<(), RewriteError> {
    for node in nodes {
        let attrs = scan_attributes(bytes, &node.open_span)?;
        if let Some(attr) = written_attribute(&attrs, source, name) {
            if let Some(range) = attr.value_range.clone() {
                let value = source[range.clone()].to_string();
                out.push((range, attr.quote.unwrap_or(b'"'), value));
            }
        }
        collect_attribute_value_spans(&node.children, source, bytes, name, out)?;
    }
    Ok(())
}

fn apply_disjoint_edits(source: &str, mut edits: Vec<(usize, usize, String)>) -> String {
    edits.sort_by_key(|edit| std::cmp::Reverse(edit.0));
    let mut result = source.to_string();
    for (start, end, replacement) in edits {
        result.replace_range(start..end, &replacement);
    }
    result
}

fn is_valid_attr_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b':' | b'.'))
}

pub(crate) fn escape_attribute_value(value: &str, quote: u8) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if quote == b'"' => out.push_str("&quot;"),
            '\'' if quote == b'\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
#[path = "../tests/ui_document/rewrite.rs"]
mod tests;
