use quick_xml::XmlVersion;

use super::*;

pub(super) fn scan_elements(
    original: &str,
    is_void: VoidTags,
) -> Result<Vec<Element>, RewriteError> {
    let bytes = original.as_bytes();
    let mut reader = Reader::from_str(original);
    let config = reader.config_mut();
    config.trim_text(false);
    // The reader tokenizes; which tag closes which is decided here, against
    // the engine's own answer for what a tag closes at. Left to itself the
    // reader would demand a `</img>` no author writes, so its own matching is
    // off and every structural refusal below is this scanner's.
    config.check_end_names = false;
    config.allow_unmatched_ends = true;
    let mut stack: Vec<Element> = Vec::new();
    let mut roots: Vec<Element> = Vec::new();

    loop {
        let before = reader.buffer_position() as usize;
        let event = reader
            .read_event()
            .map_err(|err| RewriteError::Scan(err.to_string()))?;
        let after = reader.buffer_position() as usize;
        match event {
            Event::Start(start) => {
                let mut element = located(&start, verify_open_span(bytes, before, after)?, false)?;
                // A void element closes at its own tag whether or not the
                // author wrote a slash, so it never waits on the stack for a
                // closing tag that is not coming, and it has no content span
                // for an edit to land in.
                if is_void(&element.tag) {
                    element.closed_at_tag = true;
                    attach(&mut stack, &mut roots, element);
                } else {
                    stack.push(element);
                }
            }
            Event::Empty(start) => {
                let element = located(&start, verify_open_span(bytes, before, after)?, true)?;
                attach(&mut stack, &mut roots, element);
            }
            Event::End(end) => {
                let name = String::from_utf8_lossy(end.name().as_ref()).into_owned();
                // A void element the author also closed is already attached.
                if is_void(&name) {
                    continue;
                }
                let mut element = stack
                    .pop()
                    .ok_or_else(|| RewriteError::Scan(format!("unexpected </{name}>")))?;
                if !element.tag.eq_ignore_ascii_case(&name) {
                    return Err(RewriteError::Scan(format!(
                        "</{name}> closes <{}>",
                        element.tag
                    )));
                }
                element.full_span.end = after;
                element.inner_span = element.open_span.end..before;
                attach(&mut stack, &mut roots, element);
            }
            Event::Eof => break,
            _ => {}
        }
    }

    if !stack.is_empty() {
        return Err(RewriteError::Scan("unclosed element".to_string()));
    }
    Ok(roots)
}

/// The element `start` opens, occupying `open_span` and holding nothing yet.
pub(super) fn located(
    start: &BytesStart<'_>,
    open_span: Range<usize>,
    closed_at_tag: bool,
) -> Result<Element, RewriteError> {
    Ok(Element {
        tag: String::from_utf8_lossy(start.name().as_ref()).into_owned(),
        attributes: element_attributes(start)?,
        inner_span: open_span.end..open_span.end,
        full_span: open_span.clone(),
        open_span,
        closed_at_tag,
        holds_elements: false,
        children: Vec::new(),
    })
}

pub(super) fn element_attributes(
    start: &BytesStart<'_>,
) -> Result<Vec<(String, String)>, RewriteError> {
    let mut attributes = Vec::new();
    for attr in start.html_attributes() {
        let attr = attr.map_err(|err| RewriteError::Scan(err.to_string()))?;
        let value = attr
            .normalized_value(XmlVersion::Implicit1_0)
            .map_err(|err| RewriteError::Scan(err.to_string()))?
            .into_owned();
        attributes.push((
            String::from_utf8_lossy(attr.key.as_ref()).into_owned(),
            value,
        ));
    }
    Ok(attributes)
}

pub(super) fn verify_open_span(
    bytes: &[u8],
    start: usize,
    end: usize,
) -> Result<Range<usize>, RewriteError> {
    if start >= end || bytes.get(start) != Some(&b'<') || bytes.get(end - 1) != Some(&b'>') {
        return Err(RewriteError::Scan(
            "element tag did not land on byte boundaries".to_string(),
        ));
    }
    Ok(start..end)
}

pub(super) fn attach(stack: &mut [Element], roots: &mut Vec<Element>, element: Element) {
    match stack.last_mut() {
        Some(parent) => {
            parent.holds_elements = true;
            parent.children.push(element);
        }
        None => roots.push(element),
    }
}
