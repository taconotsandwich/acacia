//! Stamping the authoring identity every editable element needs.
//!
//! Identity is added by insertion, never by rewriting the document: the
//! scanner locates each open tag's end and a `data-acacia-id` is spliced in
//! just before it, so everything the author wrote survives byte-for-byte. The
//! result is accepted only if it still compiles.

use std::collections::HashSet;

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use acacia_ui_compiler::{authored_element_role, is_authoring_identity, UiAuthoredElementRole};

use super::html_spans::HtmlSpanError;
use super::rewrite::escape_attribute_value;
use super::{authoring::check, UiDocumentError, LOCAL_ID_ATTRIBUTE};

pub fn add_missing_authoring_ids(markup: &str) -> Result<(String, usize), UiDocumentError> {
    let mut reader = Reader::from_str(markup);
    reader.config_mut().trim_text(false);
    let mut used_ids = HashSet::new();
    let mut insertions = Vec::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(start)) | Ok(Event::Empty(start)) => {
                queue_missing_authoring_id(
                    markup,
                    &start,
                    reader.buffer_position(),
                    &mut used_ids,
                    &mut insertions,
                )?;
            }
            Ok(Event::Eof) => break,
            Ok(Event::Text(_))
            | Ok(Event::End(_))
            | Ok(Event::Decl(_))
            | Ok(Event::PI(_))
            | Ok(Event::DocType(_))
            | Ok(Event::Comment(_))
            | Ok(Event::CData(_))
            | Ok(Event::GeneralRef(_)) => {}
            Err(err) => return Err(scan_error(&err)),
        }
    }

    if insertions.is_empty() {
        check(markup)?;
        return Ok((markup.to_string(), 0));
    }

    let mut updated = markup.to_string();
    for (offset, attr) in insertions.iter().rev() {
        updated.insert_str(*offset, attr);
    }
    check(&updated)?;
    Ok((updated, insertions.len()))
}

fn queue_missing_authoring_id(
    markup: &str,
    start: &BytesStart<'_>,
    end_position: u64,
    used_ids: &mut HashSet<String>,
    insertions: &mut Vec<(usize, String)>,
) -> Result<(), UiDocumentError> {
    let tag = String::from_utf8_lossy(start.name().as_ref()).into_owned();
    if authored_element_role(&tag) == UiAuthoredElementRole::Document {
        return Ok(());
    }

    let mut authored_id = None;
    let mut html_id = None;
    for attr in start.attributes() {
        let attr = attr.map_err(|err| scan_error(&err))?;
        let key = String::from_utf8_lossy(attr.key.as_ref()).into_owned();
        let value = attr
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|err| scan_error(&err))?
            .into_owned();
        match key.as_str() {
            LOCAL_ID_ATTRIBUTE => authored_id = Some(value),
            "id" => html_id = Some(value),
            _ => {}
        }
    }

    // An element that already names itself keeps that name. Whether the name
    // is usable -- present, well formed, and its own -- is the compile's
    // judgement, reported against the line the author wrote it on.
    if let Some(id) = authored_id {
        used_ids.insert(id);
        return Ok(());
    }

    let id = next_prepared_authoring_id(&tag, html_id.as_deref(), used_ids);
    used_ids.insert(id.clone());
    let offset = authoring_id_insert_offset(markup, end_position)?;
    insertions.push((
        offset,
        format!(
            " {LOCAL_ID_ATTRIBUTE}=\"{}\"",
            escape_attribute_value(&id, b'"')
        ),
    ));
    Ok(())
}

fn scan_error(error: &impl std::fmt::Display) -> UiDocumentError {
    HtmlSpanError::Scan(error.to_string()).into()
}

fn authoring_id_insert_offset(markup: &str, end_position: u64) -> Result<usize, UiDocumentError> {
    let bytes = markup.as_bytes();
    let gt = end_position
        .checked_sub(1)
        .map(|pos| pos as usize)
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
