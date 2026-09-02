//! Surgical HTML span scanner and splice engine for UI documents.
//!
//! This is the HTML sibling of `super::style::css_spans`. It locates byte
//! ranges in the *original* markup for a given `data-acacia-id` and edits the
//! file with targeted [`String::replace_range`] splices, never a full-file
//! regenerate. Everything outside a touched span — doctype, comments, inline
//! `<style>` blocks, formatting, quote styles — survives byte-for-byte.
//!
//! Every splice is validated by compiling the result the way the importer
//! will ([`super::check`]); a splice that would produce a document the project
//! cannot import returns an error carrying the operation and the reason rather
//! than letting a corrupt file escape.

use std::collections::HashSet;
use std::ops::Range;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use super::{authoring::check, UI_ELEMENT_ID_ATTR};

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

#[derive(Debug, thiserror::Error)]
pub enum HtmlSpanError {
    #[error("failed to scan UI document markup: {0}")]
    Scan(String),
    #[error("UI element '{0}' was not found in the document")]
    MissingElement(String),
    #[error("could not locate the {span} span for UI element '{element}'")]
    UnlocatableSpan { element: String, span: &'static str },
    #[error("cannot set text on '{0}' because it contains child elements")]
    TextWithChildren(String),
    #[error("cannot move UI element '{0}' into itself or its own subtree")]
    MoveIntoOwnSubtree(String),
    #[error("'{0}' is not a valid HTML attribute name")]
    InvalidAttributeName(String),
    #[error("{op} produced a document the importer rejects: {reason}")]
    Validation { op: String, reason: String },
}

/// Set (or add) an attribute on the element identified by `element_id`.
///
/// An existing attribute keeps its quote style; its value span is replaced. A
/// missing attribute is inserted just before the open tag's closing `>`.
pub fn set_attribute(
    original: &str,
    element_id: &str,
    name: &str,
    value: &str,
) -> Result<String, HtmlSpanError> {
    if !is_valid_attr_name(name) {
        return Err(HtmlSpanError::InvalidAttributeName(name.to_string()));
    }
    let tree = scan_elements(original)?;
    let element = require_element(&tree, element_id)?;
    let bytes = original.as_bytes();
    let attrs = scan_attributes(bytes, &element.open_span)?;

    let result = if let Some(attr) = attrs
        .iter()
        .find(|attr| original[attr.name_range.clone()].eq_ignore_ascii_case(name))
    {
        let mut result = original.to_string();
        match (attr.quote, attr.value_range.clone()) {
            (Some(quote), Some(value_range)) => {
                result.replace_range(value_range, &escape_attribute_value(value, quote));
            }
            _ => {
                let existing_name = original[attr.name_range.clone()].to_string();
                result.replace_range(
                    attr.full_range.clone(),
                    &format!(
                        "{existing_name}=\"{}\"",
                        escape_attribute_value(value, b'"')
                    ),
                );
            }
        }
        result
    } else {
        let offset = attribute_insert_offset(bytes, &element.open_span)?;
        let mut result = original.to_string();
        result.insert_str(
            offset,
            &format!(" {name}=\"{}\"", escape_attribute_value(value, b'"')),
        );
        result
    };

    validate(result, "set_attribute")
}

/// Remove an attribute from the element identified by `element_id`. A missing
/// attribute is a no-op that returns the original markup unchanged.
pub fn remove_attribute(
    original: &str,
    element_id: &str,
    name: &str,
) -> Result<String, HtmlSpanError> {
    let tree = scan_elements(original)?;
    let element = require_element(&tree, element_id)?;
    let bytes = original.as_bytes();
    let attrs = scan_attributes(bytes, &element.open_span)?;

    let Some(attr) = attrs
        .iter()
        .find(|attr| original[attr.name_range.clone()].eq_ignore_ascii_case(name))
    else {
        return Ok(original.to_string());
    };

    // Consume one run of whitespace before the attribute so no double space is
    // left behind between the surviving neighbours.
    let mut start = attr.full_range.start;
    while start > element.open_span.start + 1 && bytes[start - 1].is_ascii_whitespace() {
        start -= 1;
    }
    let mut result = original.to_string();
    result.replace_range(start..attr.full_range.end, "");
    validate(result, "remove_attribute")
}

/// Replace the text content of a leaf element. Elements with child elements are
/// rejected: text is a leaf property in this document model.
pub fn set_text(original: &str, element_id: &str, text: &str) -> Result<String, HtmlSpanError> {
    let tree = scan_elements(original)?;
    let element = require_element(&tree, element_id)?;
    if element.has_element_children {
        return Err(HtmlSpanError::TextWithChildren(element_id.to_string()));
    }
    if element.is_empty {
        return Err(HtmlSpanError::UnlocatableSpan {
            element: element_id.to_string(),
            span: "text",
        });
    }
    let mut result = original.to_string();
    result.replace_range(element.inner_span.clone(), &escape_text(text));
    validate(result, "set_text")
}

/// Insert `fragment` (well-formed element markup) relative to `target_id`. The
/// fragment is re-indented to sit correctly at the insertion point; everything
/// else stays byte-identical.
pub fn insert_element(
    original: &str,
    target_id: &str,
    position: InsertPosition,
    fragment: &str,
) -> Result<String, HtmlSpanError> {
    let tree = scan_elements(original)?;
    let target = require_element(&tree, target_id)?;
    let (offset, text) = build_insertion(original, target, position, fragment)?;
    let mut result = original.to_string();
    result.insert_str(offset, &text);
    validate(result, "insert_element")
}

/// Insert `fragment` as the last child of the document `<body>`. This is the
/// body-level counterpart of [`insert_element`] for authored elements that have
/// no parent element to anchor against; the `<body>` itself carries no
/// `data-acacia-id`, so it cannot be targeted by id.
pub fn insert_into_body(original: &str, fragment: &str) -> Result<String, HtmlSpanError> {
    let tree = scan_elements(original)?;
    let body = find_body(&tree).ok_or_else(|| HtmlSpanError::MissingElement("body".to_string()))?;
    let (offset, text) = build_insertion(original, body, InsertPosition::Into, fragment)?;
    let mut result = original.to_string();
    result.insert_str(offset, &text);
    validate(result, "insert_into_body")
}

/// Delete the element identified by `element_id`, including the leading
/// whitespace and trailing newline of its own line when it owns a line.
pub fn delete_element(original: &str, element_id: &str) -> Result<String, HtmlSpanError> {
    let tree = scan_elements(original)?;
    let element = require_element(&tree, element_id)?;
    let bytes = original.as_bytes();
    let removal = line_removal_range(bytes, &element.open_span, element.full_span.end);
    let mut result = original.to_string();
    result.replace_range(removal, "");
    validate(result, "delete_element")
}

/// Move an element to a new position relative to `target_id`, re-indenting the
/// moved block only. Moving an element into itself or its own subtree is
/// rejected.
pub fn move_element(
    original: &str,
    element_id: &str,
    target_id: &str,
    position: InsertPosition,
) -> Result<String, HtmlSpanError> {
    let tree = scan_elements(original)?;
    let source = require_element(&tree, element_id)?;
    if subtree_contains(source, target_id) {
        return Err(HtmlSpanError::MoveIntoOwnSubtree(element_id.to_string()));
    }
    let target = require_element(&tree, target_id)?;
    let bytes = original.as_bytes();

    // Reconstruct the source block with its original leading indent so the block
    // dedents cleanly before being re-indented at the destination.
    let source_indent = line_indent(original, &source.open_span);
    let source_block = format!(
        "{source_indent}{}",
        &original[source.open_span.start..source.full_span.end]
    );
    let (insert_at, insert_text) = build_insertion(original, target, position, &source_block)?;
    let removal = line_removal_range(bytes, &source.open_span, source.full_span.end);

    let edits = vec![
        (removal.start, removal.end, String::new()),
        (insert_at, insert_at, insert_text),
    ];
    let result = apply_disjoint_edits(original, edits);
    validate(result, "move_element")
}

/// Duplicate the element identified by `element_id`, inserting the copy as the
/// immediately following sibling of the original. Every element in the copied
/// subtree is re-stamped with a fresh `data-acacia-id`, unique against every id
/// already present in the document, so ids stay unique per document; the
/// original and everything outside the insertion point stay byte-identical.
/// Returns the rewritten markup and the copied root's fresh id.
pub fn duplicate_element(
    original: &str,
    element_id: &str,
) -> Result<(String, String), HtmlSpanError> {
    let tree = scan_elements(original)?;
    let source = require_element(&tree, element_id)?;

    // Re-anchor the source block with its own line's indent so the copy dedents
    // cleanly before being re-indented at the insertion point, exactly as a move
    // does; then re-stamp its ids before it re-enters the document.
    let source_indent = line_indent(original, &source.open_span);
    let source_block = format!(
        "{source_indent}{}",
        &original[source.open_span.start..source.full_span.end]
    );
    let mut taken = HashSet::new();
    collect_element_ids(&tree, &mut taken);
    let (copy_block, new_root_id) = restamp_authoring_ids(&source_block, &mut taken)?;

    let (offset, text) = build_insertion(original, source, InsertPosition::After, &copy_block)?;
    let mut result = original.to_string();
    result.insert_str(offset, &text);
    let result = validate(result, "duplicate_element")?;
    Ok((result, new_root_id))
}

mod attributes;
mod ids;
mod insertion;
mod scanner;

use attributes::*;
use ids::*;
use insertion::*;
use scanner::*;

/// A located element: byte spans over the original markup plus the structural
/// facts the splice operations need.
struct RawElement {
    id: Option<String>,
    tag: String,
    /// `<tag ...>` (or `<tag .../>` for the self-closing form).
    open_span: Range<usize>,
    /// Open tag through matching close tag (equals `open_span` when empty).
    full_span: Range<usize>,
    /// Content between the open tag's `>` and the closing tag's `<`.
    inner_span: Range<usize>,
    /// True for the self-closing `<tag/>` form.
    is_empty: bool,
    has_element_children: bool,
    children: Vec<RawElement>,
}

struct AttrSpan {
    name_range: Range<usize>,
    /// The characters inside the quotes, or the raw unquoted token.
    value_range: Option<Range<usize>>,
    quote: Option<u8>,
    /// `name`, or `name="value"` including the quotes.
    full_range: Range<usize>,
}

fn apply_disjoint_edits(original: &str, mut edits: Vec<(usize, usize, String)>) -> String {
    edits.sort_by(|a, b| b.0.cmp(&a.0));
    let mut result = original.to_string();
    for (start, end, replacement) in edits {
        result.replace_range(start..end, &replacement);
    }
    result
}

// --- validation + escaping ----------------------------------------------

fn validate(result: String, op: &str) -> Result<String, HtmlSpanError> {
    match check(&result) {
        Ok(()) => Ok(result),
        Err(err) => Err(HtmlSpanError::Validation {
            op: op.to_string(),
            reason: err.to_string(),
        }),
    }
}

fn is_valid_attr_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b':' | b'.'))
}

pub(super) fn escape_attribute_value(value: &str, quote: u8) -> String {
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
#[path = "../tests/ui_document/html_spans/mod.rs"]
mod tests;
