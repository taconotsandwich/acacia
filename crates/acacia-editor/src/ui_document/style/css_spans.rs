use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CssRuleSpan {
    pub(super) selector_range: Range<usize>,
    pub(super) declarations: Vec<CssDeclarationSpan>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CssDeclarationSpan {
    pub(super) property_range: Range<usize>,
    pub(super) value_range: Range<usize>,
}

pub(super) fn css_rule_spans(css: &str) -> Vec<CssRuleSpan> {
    let mut spans = Vec::new();
    let mut search_from = 0;
    let mut selector_start = 0;
    while let Some(open_brace) = find_next_css_open_brace(css, search_from) {
        let selector_range = trimmed_css_selector_range(css, selector_start..open_brace);
        let Some(close_brace) = find_matching_css_close_brace(css, open_brace) else {
            break;
        };
        let selector = css[selector_range.clone()].trim();
        if !selector.is_empty() && !selector.starts_with('@') {
            spans.push(CssRuleSpan {
                selector_range,
                declarations: css_declaration_spans(css, open_brace + 1..close_brace),
            });
        }
        search_from = close_brace + 1;
        selector_start = search_from;
    }
    spans
}

fn trimmed_css_selector_range(source: &str, range: Range<usize>) -> Range<usize> {
    let mut range = trimmed_range(source, range);
    loop {
        let slice = &source[range.clone()];
        if !slice.starts_with("/*") {
            return range;
        }
        let Some(end) = slice.find("*/") else {
            return range;
        };
        range.start += end + 2;
        range = trimmed_range(source, range);
    }
}

fn css_declaration_spans(css: &str, body_range: Range<usize>) -> Vec<CssDeclarationSpan> {
    let mut declarations = Vec::new();
    let mut declaration_start = body_range.start;
    let mut position = body_range.start;
    while position < body_range.end {
        let Some((separator, next_position)) =
            find_next_css_declaration_separator(css, position, body_range.end)
        else {
            break;
        };
        let segment = trimmed_range(css, declaration_start..separator);
        if !segment.is_empty() {
            if let Some(colon) = find_css_declaration_colon(css, segment.clone()) {
                let property_range = trimmed_range(css, segment.start..colon);
                let value_range = trimmed_range(css, colon + 1..segment.end);
                if !property_range.is_empty() && !value_range.is_empty() {
                    declarations.push(CssDeclarationSpan {
                        property_range,
                        value_range,
                    });
                }
            }
        }
        declaration_start = next_position;
        if next_position <= position {
            break;
        }
        position = next_position;
    }
    declarations
}

fn find_next_css_open_brace(css: &str, mut position: usize) -> Option<usize> {
    let bytes = css.as_bytes();
    let mut quote = None;
    while position < bytes.len() {
        if skip_css_comment(bytes, &mut position) {
            continue;
        }
        let byte = bytes[position];
        if let Some(quote_byte) = quote {
            if byte == b'\\' {
                position = position.saturating_add(2);
                continue;
            }
            if byte == quote_byte {
                quote = None;
            }
            position += 1;
            continue;
        }
        match byte {
            b'\'' | b'"' => quote = Some(byte),
            b'{' => return Some(position),
            _ => {}
        }
        position += 1;
    }
    None
}

pub(super) fn find_matching_css_close_brace(css: &str, mut position: usize) -> Option<usize> {
    let bytes = css.as_bytes();
    let mut quote = None;
    let mut depth = 0usize;
    while position < bytes.len() {
        if skip_css_comment(bytes, &mut position) {
            continue;
        }
        let byte = bytes[position];
        if let Some(quote_byte) = quote {
            if byte == b'\\' {
                position = position.saturating_add(2);
                continue;
            }
            if byte == quote_byte {
                quote = None;
            }
            position += 1;
            continue;
        }
        match byte {
            b'\'' | b'"' => quote = Some(byte),
            b'{' => depth += 1,
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(position);
                }
            }
            _ => {}
        }
        position += 1;
    }
    None
}

fn find_next_css_declaration_separator(
    css: &str,
    mut position: usize,
    end: usize,
) -> Option<(usize, usize)> {
    let bytes = css.as_bytes();
    let mut quote = None;
    let mut paren_depth = 0usize;
    while position < end {
        if skip_css_comment(bytes, &mut position) {
            continue;
        }
        let byte = bytes[position];
        if let Some(quote_byte) = quote {
            if byte == b'\\' {
                position = position.saturating_add(2).min(end);
                continue;
            }
            if byte == quote_byte {
                quote = None;
            }
            position += 1;
            continue;
        }
        match byte {
            b'\'' | b'"' => quote = Some(byte),
            b'(' => paren_depth += 1,
            b')' => paren_depth = paren_depth.saturating_sub(1),
            b';' if paren_depth == 0 => return Some((position, position + 1)),
            _ => {}
        }
        position += 1;
    }
    Some((end, end))
}

fn find_css_declaration_colon(css: &str, range: Range<usize>) -> Option<usize> {
    let bytes = css.as_bytes();
    let mut position = range.start;
    let mut quote = None;
    let mut paren_depth = 0usize;
    while position < range.end {
        if skip_css_comment(bytes, &mut position) {
            continue;
        }
        let byte = bytes[position];
        if let Some(quote_byte) = quote {
            if byte == b'\\' {
                position = position.saturating_add(2).min(range.end);
                continue;
            }
            if byte == quote_byte {
                quote = None;
            }
            position += 1;
            continue;
        }
        match byte {
            b'\'' | b'"' => quote = Some(byte),
            b'(' => paren_depth += 1,
            b')' => paren_depth = paren_depth.saturating_sub(1),
            b':' if paren_depth == 0 => return Some(position),
            _ => {}
        }
        position += 1;
    }
    None
}

fn skip_css_comment(bytes: &[u8], position: &mut usize) -> bool {
    if *position + 1 >= bytes.len() || bytes[*position] != b'/' || bytes[*position + 1] != b'*' {
        return false;
    }
    *position += 2;
    while *position + 1 < bytes.len() {
        if bytes[*position] == b'*' && bytes[*position + 1] == b'/' {
            *position += 2;
            return true;
        }
        *position += 1;
    }
    *position = bytes.len();
    true
}

fn trimmed_range(source: &str, range: Range<usize>) -> Range<usize> {
    let mut start = range.start;
    let mut end = range.end;
    while start < end {
        let Some(ch) = source[start..end].chars().next() else {
            break;
        };
        if !ch.is_whitespace() {
            break;
        }
        start += ch.len_utf8();
    }
    while end > start {
        let Some(ch) = source[start..end].chars().next_back() else {
            break;
        };
        if !ch.is_whitespace() {
            break;
        }
        end -= ch.len_utf8();
    }
    start..end
}
