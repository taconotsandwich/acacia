use quick_xml::XmlVersion;

use super::*;

pub(super) fn scan_elements(original: &str) -> Result<Vec<RawElement>, HtmlSpanError> {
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

pub(super) fn verify_open_span(
    bytes: &[u8],
    start: usize,
    end: usize,
) -> Result<Range<usize>, HtmlSpanError> {
    if start >= end || bytes.get(start) != Some(&b'<') || bytes.get(end - 1) != Some(&b'>') {
        return Err(HtmlSpanError::Scan(
            "element tag did not land on byte boundaries".to_string(),
        ));
    }
    Ok(start..end)
}

pub(super) fn attach(stack: &mut [RawElement], roots: &mut Vec<RawElement>, element: RawElement) {
    match stack.last_mut() {
        Some(parent) => {
            parent.has_element_children = true;
            parent.children.push(element);
        }
        None => roots.push(element),
    }
}

pub(super) fn element_tag(start: &BytesStart<'_>) -> String {
    String::from_utf8_lossy(start.name().as_ref()).into_owned()
}

pub(super) fn element_id(start: &BytesStart<'_>) -> Result<Option<String>, HtmlSpanError> {
    for attr in start.attributes() {
        let attr = attr.map_err(|err| HtmlSpanError::Scan(err.to_string()))?;
        if attr.key.as_ref() == UI_ELEMENT_ID_ATTR.as_bytes() {
            let value = attr
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(|err| HtmlSpanError::Scan(err.to_string()))?
                .into_owned();
            return Ok(Some(value));
        }
    }
    Ok(None)
}

pub(super) fn find<'a>(nodes: &'a [RawElement], id: &str) -> Option<&'a RawElement> {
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

pub(super) fn require_element<'a>(
    nodes: &'a [RawElement],
    id: &str,
) -> Result<&'a RawElement, HtmlSpanError> {
    find(nodes, id).ok_or_else(|| HtmlSpanError::MissingElement(id.to_string()))
}

pub(super) fn find_body(nodes: &[RawElement]) -> Option<&RawElement> {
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

pub(super) fn subtree_contains(element: &RawElement, id: &str) -> bool {
    if element.id.as_deref() == Some(id) {
        return true;
    }
    element
        .children
        .iter()
        .any(|child| subtree_contains(child, id))
}

// --- attribute scanning --------------------------------------------------
