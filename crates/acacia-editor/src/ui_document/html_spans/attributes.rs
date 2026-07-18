use super::*;

pub(super) fn scan_attributes(
    bytes: &[u8],
    open_span: &Range<usize>,
) -> Result<Vec<AttrSpan>, HtmlSpanError> {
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

pub(super) fn attribute_insert_offset(
    bytes: &[u8],
    open_span: &Range<usize>,
) -> Result<usize, HtmlSpanError> {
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
