//! Stamping the authoring identity every editable element needs.
//!
//! Identity is added by insertion, never by rewriting the document: the
//! scanner locates each open tag's end and a `data-acacia-id` is spliced in
//! just before it, so everything the author wrote survives byte-for-byte. The
//! result is accepted only if it still compiles.

use std::path::Path;

use std::collections::HashSet;

use acacia_ui_compiler::{
    authored_element_is_void, authored_element_role, is_authoring_identity, UiAuthoredElementRole,
};

use super::html_spans::HtmlSpanError;
use super::rewrite::{escape_attribute_value, SourceTree};
use super::{authoring::check, UiDocumentError, LOCAL_ID_ATTRIBUTE};

pub fn add_missing_authoring_ids(
    path: Option<&Path>,
    markup: &str,
) -> Result<(String, usize), UiDocumentError> {
    let tree =
        SourceTree::scan(markup, authored_element_is_void).map_err(|error| scan_error(&error))?;
    // Reserve existing identities before assigning any new ones, including
    // identities authored later in the file.
    let mut used_ids = tree
        .attribute_values(LOCAL_ID_ATTRIBUTE)
        .into_iter()
        .map(str::to_owned)
        .collect::<HashSet<_>>();
    let mut insertions = Vec::new();
    for element in tree.elements() {
        if authored_element_role(element.tag()) == UiAuthoredElementRole::Document
            || element.attribute(LOCAL_ID_ATTRIBUTE).is_some()
        {
            continue;
        }
        let id = next_prepared_authoring_id(element.tag(), element.attribute("id"), &used_ids);
        used_ids.insert(id.clone());
        let offset = authoring_id_insert_offset(markup, element.open_tag_end())?;
        insertions.push((
            offset,
            format!(
                " {LOCAL_ID_ATTRIBUTE}=\"{}\"",
                escape_attribute_value(&id, b'"')
            ),
        ));
    }
    let mut updated = markup.to_string();
    for (offset, attr) in insertions.iter().rev() {
        updated.insert_str(*offset, attr);
    }
    check(path, &updated)?;
    Ok((updated, insertions.len()))
}

fn scan_error(error: &impl std::fmt::Display) -> UiDocumentError {
    HtmlSpanError::Scan(error.to_string()).into()
}

fn authoring_id_insert_offset(markup: &str, end_position: usize) -> Result<usize, UiDocumentError> {
    let bytes = markup.as_bytes();
    let gt = end_position
        .checked_sub(1)
        .filter(|pos| *pos < bytes.len() && bytes[*pos] == b'>')
        .ok_or_else(|| {
            UiDocumentError::from(HtmlSpanError::Scan(
                "an open tag ends outside the document".to_owned(),
            ))
        })?;
    let mut offset = gt;
    while offset > 0 && bytes[offset - 1].is_ascii_whitespace() {
        offset -= 1;
    }
    if offset > 0 && bytes[offset - 1] == b'/' {
        offset -= 1;
        while offset > 0 && bytes[offset - 1].is_ascii_whitespace() {
            offset -= 1;
        }
    }
    Ok(offset)
}

fn next_prepared_authoring_id(
    tag: &str,
    html_id: Option<&str>,
    used_ids: &HashSet<String>,
) -> String {
    let base = html_id
        .map(normalize_authoring_id_base)
        .filter(|candidate| !candidate.is_empty())
        .unwrap_or_else(|| normalize_authoring_id_base(tag));
    if !used_ids.contains(base.as_str()) {
        return base;
    }
    for index in 2.. {
        let candidate = format!("{base}-{index}");
        if !used_ids.contains(candidate.as_str()) {
            return candidate;
        }
    }
    unreachable!("unbounded id suffix search should always find a free id")
}

/// Shape `value` into a base the compiler accepts as an identity.
///
/// What an identity is belongs to the compiler, so a base it would refuse is
/// prefixed rather than judged here by a second grammar.
fn normalize_authoring_id_base(value: &str) -> String {
    let mut output = String::new();
    let mut last_was_separator = false;
    for ch in value.trim().chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
            output.push(ch);
            last_was_separator = false;
        } else if !last_was_separator {
            output.push('-');
            last_was_separator = true;
        }
    }
    let trimmed = output.trim_matches('-');
    if is_authoring_identity(trimmed) {
        trimmed.to_string()
    } else if trimmed.is_empty() {
        "element".to_string()
    } else {
        format!("element-{trimmed}")
    }
}
