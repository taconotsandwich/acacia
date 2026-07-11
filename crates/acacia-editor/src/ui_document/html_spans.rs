//! Surgical HTML span scanner and splice engine for UI documents.
//!
//! This is the HTML sibling of [`super::style::css_spans`]. It locates byte
//! ranges in the *original* markup for a given `data-acacia-id` and edits the
//! file with targeted [`String::replace_range`] splices, never a full-file
//! regenerate. Everything outside a touched span — doctype, comments, inline
//! `<style>` blocks, formatting, quote styles — survives byte-for-byte.
//!
//! Every splice is validated by reparsing the result with the crate authoring
//! parser ([`super::parse_ui_document`]); a splice that would produce markup the
//! parser rejects returns an error carrying the operation and the reason rather
//! than letting a corrupt file escape.

use std::collections::HashSet;
use std::ops::Range;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use super::{parse_ui_document, UI_ELEMENT_ID_ATTR};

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
    #[error("{op} produced markup the authoring parser rejects: {reason}")]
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
                result.replace_range(value_range, &escape_attr_value(value, quote));
            }
            _ => {
                let existing_name = original[attr.name_range.clone()].to_string();
                result.replace_range(
                    attr.full_range.clone(),
                    &format!("{existing_name}=\"{}\"", escape_attr_value(value, b'"')),
                );
            }
        }
        result
    } else {
        let offset = attribute_insert_offset(bytes, &element.open_span)?;
        let mut result = original.to_string();
        result.insert_str(
            offset,
            &format!(" {name}=\"{}\"", escape_attr_value(value, b'"')),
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

fn collect_element_ids(nodes: &[RawElement], out: &mut HashSet<String>) {
    for node in nodes {
        if let Some(id) = &node.id {
            out.insert(id.clone());
        }
        collect_element_ids(&node.children, out);
    }
}

/// Replace every `data-acacia-id` value in `block` with a fresh id unique
/// against `taken` (which is extended with each id as it is minted). Returns the
/// re-stamped block and the id assigned to its root element.
fn restamp_authoring_ids(
    block: &str,
    taken: &mut HashSet<String>,
) -> Result<(String, String), HtmlSpanError> {
    let tree = scan_elements(block)?;
    let bytes = block.as_bytes();
    let mut spans = Vec::new();
    collect_authoring_id_spans(&tree, block, bytes, &mut spans)?;

    let mut edits = Vec::with_capacity(spans.len());
    let mut root_id = None;
    for (value_range, quote, old_id) in spans {
        let fresh = fresh_copy_id(&old_id, taken);
        if root_id.is_none() {
            root_id = Some(fresh.clone());
        }
        edits.push((
            value_range.start,
            value_range.end,
            escape_attr_value(&fresh, quote),
        ));
    }
    let root_id = root_id.ok_or(HtmlSpanError::UnlocatableSpan {
        element: String::new(),
        span: "data-acacia-id",
    })?;
    Ok((apply_disjoint_edits(block, edits), root_id))
}

/// Pre-order walk collecting, for each element that carries a `data-acacia-id`,
/// the value byte-range, its quote character, and its current id. Pre-order puts
/// the subtree root first so its fresh id is the returned root id.
fn collect_authoring_id_spans(
    nodes: &[RawElement],
    block: &str,
    bytes: &[u8],
    out: &mut Vec<(Range<usize>, u8, String)>,
) -> Result<(), HtmlSpanError> {
    for node in nodes {
        if let Some(id) = &node.id {
            let attrs = scan_attributes(bytes, &node.open_span)?;
            if let Some(attr) = attrs.iter().find(|attr| {
                block[attr.name_range.clone()].eq_ignore_ascii_case(UI_ELEMENT_ID_ATTR)
            }) {
                if let Some(value_range) = attr.value_range.clone() {
                    out.push((value_range, attr.quote.unwrap_or(b'"'), id.clone()));
                }
            }
        }
        collect_authoring_id_spans(&node.children, block, bytes, out)?;
    }
    Ok(())
}

fn fresh_copy_id(base: &str, taken: &mut HashSet<String>) -> String {
    let candidate = format!("{base}-copy");
    if taken.insert(candidate.clone()) {
        return candidate;
    }
    for index in 2.. {
        let candidate = format!("{base}-copy-{index}");
        if taken.insert(candidate.clone()) {
            return candidate;
        }
    }
    unreachable!("unbounded id suffix search should always find a free id")
}

// --- scanner -------------------------------------------------------------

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

fn scan_elements(original: &str) -> Result<Vec<RawElement>, HtmlSpanError> {
    let bytes = original.as_bytes();
    let mut reader = Reader::from_str(original);
    reader.config_mut().trim_text(false);
    let mut stack: Vec<RawElement> = Vec::new();
    let mut roots: Vec<RawElement> = Vec::new();

    loop {
        let before = reader.buffer_position() as usize;
        let event = reader
            .read_event()
            .map_err(|err| HtmlSpanError::Scan(err.to_string()))?;
        let after = reader.buffer_position() as usize;
        match event {
            Event::Start(start) => {
                let open_span = verify_open_span(bytes, before, after)?;
                stack.push(RawElement {
                    id: element_id(&start)?,
                    tag: element_tag(&start),
                    open_span: open_span.clone(),
                    full_span: open_span.clone(),
                    inner_span: open_span.end..open_span.end,
                    is_empty: false,
                    has_element_children: false,
                    children: Vec::new(),
                });
            }
            Event::Empty(start) => {
                let open_span = verify_open_span(bytes, before, after)?;
                let element = RawElement {
                    id: element_id(&start)?,
                    tag: element_tag(&start),
                    open_span: open_span.clone(),
                    full_span: open_span.clone(),
                    inner_span: open_span.end..open_span.end,
                    is_empty: true,
                    has_element_children: false,
                    children: Vec::new(),
                };
                attach(&mut stack, &mut roots, element);
            }
            Event::End(_) => {
                let mut element = stack
                    .pop()
                    .ok_or_else(|| HtmlSpanError::Scan("unexpected closing tag".to_string()))?;
                element.full_span.end = after;
                element.inner_span = element.open_span.end..before;
                attach(&mut stack, &mut roots, element);
            }
            Event::Eof => break,
            _ => {}
        }
    }

    if !stack.is_empty() {
        return Err(HtmlSpanError::Scan("unclosed element".to_string()));
    }
    Ok(roots)
}

fn verify_open_span(bytes: &[u8], start: usize, end: usize) -> Result<Range<usize>, HtmlSpanError> {
    if start >= end || bytes.get(start) != Some(&b'<') || bytes.get(end - 1) != Some(&b'>') {
        return Err(HtmlSpanError::Scan(
            "element tag did not land on byte boundaries".to_string(),
        ));
    }
    Ok(start..end)
}

fn attach(stack: &mut [RawElement], roots: &mut Vec<RawElement>, element: RawElement) {
    match stack.last_mut() {
        Some(parent) => {
            parent.has_element_children = true;
            parent.children.push(element);
        }
        None => roots.push(element),
    }
}

fn element_tag(start: &BytesStart<'_>) -> String {
    String::from_utf8_lossy(start.name().as_ref()).into_owned()
}

fn element_id(start: &BytesStart<'_>) -> Result<Option<String>, HtmlSpanError> {
    for attr in start.attributes() {
        let attr = attr.map_err(|err| HtmlSpanError::Scan(err.to_string()))?;
        if attr.key.as_ref() == UI_ELEMENT_ID_ATTR.as_bytes() {
            let value = attr
                .unescape_value()
                .map_err(|err| HtmlSpanError::Scan(err.to_string()))?
                .into_owned();
            return Ok(Some(value));
        }
    }
    Ok(None)
}

fn find<'a>(nodes: &'a [RawElement], id: &str) -> Option<&'a RawElement> {
    for node in nodes {
        if node.id.as_deref() == Some(id) {
            return Some(node);
        }
        if let Some(found) = find(&node.children, id) {
            return Some(found);
        }
    }
    None
}

fn require_element<'a>(nodes: &'a [RawElement], id: &str) -> Result<&'a RawElement, HtmlSpanError> {
    find(nodes, id).ok_or_else(|| HtmlSpanError::MissingElement(id.to_string()))
}

fn find_body(nodes: &[RawElement]) -> Option<&RawElement> {
    for node in nodes {
        if node.tag.eq_ignore_ascii_case("body") {
            return Some(node);
        }
        if let Some(found) = find_body(&node.children) {
            return Some(found);
        }
    }
    None
}

fn subtree_contains(element: &RawElement, id: &str) -> bool {
    if element.id.as_deref() == Some(id) {
        return true;
    }
    element
        .children
        .iter()
        .any(|child| subtree_contains(child, id))
}

// --- attribute scanning --------------------------------------------------

struct AttrSpan {
    name_range: Range<usize>,
    /// The characters inside the quotes, or the raw unquoted token.
    value_range: Option<Range<usize>>,
    quote: Option<u8>,
    /// `name`, or `name="value"` including the quotes.
    full_range: Range<usize>,
}

fn scan_attributes(bytes: &[u8], open_span: &Range<usize>) -> Result<Vec<AttrSpan>, HtmlSpanError> {
    let start = open_span.start;
    let end = open_span.end;
    let mut pos = start + 1;
    while pos < end && !bytes[pos].is_ascii_whitespace() && !matches!(bytes[pos], b'>' | b'/') {
        pos += 1; // skip the tag name
    }

    let mut attrs = Vec::new();
    loop {
        while pos < end && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos >= end || bytes[pos] == b'>' {
            break;
        }
        if bytes[pos] == b'/' {
            pos += 1;
            continue;
        }

        let name_start = pos;
        while pos < end
            && !bytes[pos].is_ascii_whitespace()
            && !matches!(bytes[pos], b'=' | b'>' | b'/')
        {
            pos += 1;
        }
        if pos == name_start {
            return Err(HtmlSpanError::Scan(
                "unexpected character in element attributes".to_string(),
            ));
        }
        let name_range = name_start..pos;

        let mut after_name = pos;
        while after_name < end && bytes[after_name].is_ascii_whitespace() {
            after_name += 1;
        }
        if after_name < end && bytes[after_name] == b'=' {
            let mut vpos = after_name + 1;
            while vpos < end && bytes[vpos].is_ascii_whitespace() {
                vpos += 1;
            }
            if vpos < end && matches!(bytes[vpos], b'"' | b'\'') {
                let quote = bytes[vpos];
                let inner_start = vpos + 1;
                let mut cursor = inner_start;
                while cursor < end && bytes[cursor] != quote {
                    cursor += 1;
                }
                if cursor >= end {
                    return Err(HtmlSpanError::Scan(
                        "unterminated attribute value".to_string(),
                    ));
                }
                attrs.push(AttrSpan {
                    name_range,
                    value_range: Some(inner_start..cursor),
                    quote: Some(quote),
                    full_range: name_start..cursor + 1,
                });
                pos = cursor + 1;
            } else {
                let inner_start = vpos;
                let mut cursor = vpos;
                while cursor < end && !bytes[cursor].is_ascii_whitespace() && bytes[cursor] != b'>'
                {
                    cursor += 1;
                }
                attrs.push(AttrSpan {
                    name_range,
                    value_range: Some(inner_start..cursor),
                    quote: None,
                    full_range: name_start..cursor,
                });
                pos = cursor;
            }
        } else {
            attrs.push(AttrSpan {
                name_range: name_range.clone(),
                value_range: None,
                quote: None,
                full_range: name_range,
            });
            pos = after_name;
        }
    }
    Ok(attrs)
}

fn attribute_insert_offset(bytes: &[u8], open_span: &Range<usize>) -> Result<usize, HtmlSpanError> {
    let gt = open_span.end - 1;
    if bytes.get(gt) != Some(&b'>') {
        return Err(HtmlSpanError::Scan("open tag has no '>'".to_string()));
    }
    let mut offset = gt;
    while offset > open_span.start && bytes[offset - 1].is_ascii_whitespace() {
        offset -= 1;
    }
    if offset > open_span.start && bytes[offset - 1] == b'/' {
        offset -= 1;
        while offset > open_span.start && bytes[offset - 1].is_ascii_whitespace() {
            offset -= 1;
        }
    }
    Ok(offset)
}

// --- insertion + indentation --------------------------------------------

fn build_insertion(
    original: &str,
    target: &RawElement,
    position: InsertPosition,
    raw_block: &str,
) -> Result<(usize, String), HtmlSpanError> {
    let bytes = original.as_bytes();
    let target_indent = line_indent(original, &target.open_span).to_string();

    match position {
        InsertPosition::Before => {
            let line_start = line_start_of(bytes, target.open_span.start);
            let block = place_block(raw_block, &target_indent);
            if bytes[line_start..target.open_span.start]
                .iter()
                .all(u8::is_ascii_whitespace)
            {
                Ok((line_start, format!("{block}\n")))
            } else {
                // The target shares its line with preceding markup. Inserting at
                // the line start would escape the target's parent (and can even
                // put the fragment before `<html>` in a minified document).
                // Keep inline markup inline and splice directly before the tag.
                Ok((target.open_span.start, block))
            }
        }
        InsertPosition::After => {
            let block = place_block(raw_block, &target_indent);
            Ok((target.full_span.end, format!("\n{block}")))
        }
        InsertPosition::Into => {
            if target.is_empty {
                return Err(HtmlSpanError::UnlocatableSpan {
                    element: target.id.clone().unwrap_or_default(),
                    span: "children",
                });
            }
            let child_indent = format!("{target_indent}  ");
            let block = place_block(raw_block, &child_indent);
            let close_start = target.inner_span.end;
            let close_line_start = line_start_of(bytes, close_start);
            let close_prefix = &original[close_line_start..close_start];
            if close_prefix.trim().is_empty() && close_line_start < close_start {
                // The closing tag owns its line: slot the child above it.
                Ok((close_line_start, format!("{block}\n")))
            } else {
                // Inline element (e.g. `<panel></panel>`): break it open.
                Ok((close_start, format!("\n{block}\n{target_indent}")))
            }
        }
    }
}

/// The whitespace prefix of the line the tag opens on, or `""` when the line
/// carries other content before the tag.
fn line_indent<'a>(original: &'a str, open_span: &Range<usize>) -> &'a str {
    let start = line_start_of(original.as_bytes(), open_span.start);
    let prefix = &original[start..open_span.start];
    if prefix.bytes().all(|byte| byte.is_ascii_whitespace()) {
        prefix
    } else {
        ""
    }
}

fn line_start_of(bytes: &[u8], pos: usize) -> usize {
    let mut start = pos;
    while start > 0 && bytes[start - 1] != b'\n' {
        start -= 1;
    }
    start
}

/// Remove the element together with its own line's indentation and trailing
/// newline when it owns a line; otherwise remove only the element's own bytes.
fn line_removal_range(bytes: &[u8], open_span: &Range<usize>, full_end: usize) -> Range<usize> {
    let line_start = line_start_of(bytes, open_span.start);
    let owns_line = bytes[line_start..open_span.start]
        .iter()
        .all(u8::is_ascii_whitespace);
    if !owns_line {
        return open_span.start..full_end;
    }
    let mut end = full_end;
    if bytes.get(end) == Some(&b'\r') {
        end += 1;
    }
    if bytes.get(end) == Some(&b'\n') {
        end += 1;
    }
    line_start..end
}

/// Re-indent a block so every non-blank line begins with `indent`, after
/// stripping the block's own common leading indentation.
fn place_block(fragment: &str, indent: &str) -> String {
    let trimmed = fragment.trim_matches(|c| c == '\n' || c == '\r');
    let dedented = dedent(trimmed);
    let mut out = String::new();
    for (index, line) in dedented.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        if !line.trim().is_empty() {
            out.push_str(indent);
            out.push_str(line);
        }
    }
    out
}

fn dedent(text: &str) -> String {
    let indent = common_indent(text);
    if indent.is_empty() {
        return text.to_string();
    }
    text.split('\n')
        .map(|line| line.strip_prefix(indent.as_str()).unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n")
}

fn common_indent(text: &str) -> String {
    let mut common: Option<&str> = None;
    for line in text.split('\n') {
        if line.trim().is_empty() {
            continue;
        }
        let ws_len = line.len() - line.trim_start().len();
        let ws = &line[..ws_len];
        common = Some(match common {
            None => ws,
            Some(current) => common_prefix(current, ws),
        });
    }
    common.unwrap_or("").to_string()
}

fn common_prefix<'a>(a: &'a str, b: &str) -> &'a str {
    let len = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
    &a[..len]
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
    match parse_ui_document(&result) {
        Ok(_) => Ok(result),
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

fn escape_attr_value(value: &str, quote: u8) -> String {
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
mod tests;
