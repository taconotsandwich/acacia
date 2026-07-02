use super::super::{attr_value, UiDocumentElement};
use super::split_css_top_level;

#[derive(Clone, Debug)]
pub(super) struct StyleMatchElement {
    tag: String,
    html_id: Option<String>,
    classes: Vec<String>,
    pub(super) inline_style: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SelectorCombinator {
    Descendant,
    Child,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SelectorPart {
    simple: String,
    combinator_to_left: SelectorCombinator,
}

pub(super) fn element_path(
    root: &UiDocumentElement,
    element_id: &str,
) -> Option<Vec<StyleMatchElement>> {
    let mut path = Vec::new();
    if push_element_path(root, element_id, &mut path) {
        Some(path)
    } else {
        None
    }
}

fn push_element_path(
    element: &UiDocumentElement,
    element_id: &str,
    path: &mut Vec<StyleMatchElement>,
) -> bool {
    path.push(StyleMatchElement {
        tag: element.tag.clone(),
        html_id: attr_value(element, "id"),
        classes: attr_value(element, "class")
            .unwrap_or_default()
            .split_whitespace()
            .map(ToString::to_string)
            .collect(),
        inline_style: attr_value(element, "style"),
    });
    if element.id == element_id {
        return true;
    }
    for child in &element.children {
        if push_element_path(child, element_id, path) {
            return true;
        }
    }
    path.pop();
    false
}

pub(super) fn split_selector_list(selector: &str) -> Vec<String> {
    split_css_top_level(selector, ',')
}

pub(super) fn selector_matches_path(selector: &str, path: &[StyleMatchElement]) -> bool {
    let parts = parse_selector_parts(selector);
    if parts.is_empty() || path.is_empty() {
        return false;
    }
    match_selector_part(&parts, parts.len() - 1, path, path.len() - 1)
}

fn parse_selector_parts(selector: &str) -> Vec<SelectorPart> {
    let bytes = selector.as_bytes();
    let mut position = 0usize;
    let mut parts = Vec::new();
    let mut combinator = SelectorCombinator::Descendant;
    while position < bytes.len() {
        while position < bytes.len() && bytes[position].is_ascii_whitespace() {
            position += 1;
            combinator = SelectorCombinator::Descendant;
        }
        if position >= bytes.len() {
            break;
        }
        if bytes[position] == b'>' {
            combinator = SelectorCombinator::Child;
            position += 1;
            continue;
        }
        let start = position;
        let mut quote = None;
        let mut bracket_depth = 0usize;
        while position < bytes.len() {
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
                b'[' => bracket_depth += 1,
                b']' => bracket_depth = bracket_depth.saturating_sub(1),
                b'>' if bracket_depth == 0 => break,
                byte if byte.is_ascii_whitespace() && bracket_depth == 0 => break,
                _ => {}
            }
            position += 1;
        }
        let simple = selector[start..position].trim();
        if !simple.is_empty() {
            parts.push(SelectorPart {
                simple: simple.to_string(),
                combinator_to_left: combinator,
            });
            combinator = SelectorCombinator::Descendant;
        }
    }
    parts
}

fn match_selector_part(
    parts: &[SelectorPart],
    part_index: usize,
    path: &[StyleMatchElement],
    element_index: usize,
) -> bool {
    if !simple_selector_matches(&parts[part_index].simple, &path[element_index]) {
        return false;
    }
    if part_index == 0 {
        return true;
    }
    match parts[part_index].combinator_to_left {
        SelectorCombinator::Child => {
            element_index > 0 && match_selector_part(parts, part_index - 1, path, element_index - 1)
        }
        SelectorCombinator::Descendant => {
            if element_index == 0 {
                return false;
            }
            for ancestor in (0..element_index).rev() {
                if match_selector_part(parts, part_index - 1, path, ancestor) {
                    return true;
                }
            }
            false
        }
    }
}

fn simple_selector_matches(selector: &str, element: &StyleMatchElement) -> bool {
    if selector.is_empty() {
        return false;
    }
    if selector == "*" {
        return true;
    }
    if selector.contains('[')
        || selector.contains('+')
        || selector.contains('~')
        || selector.contains("::")
    {
        return false;
    }

    let bytes = selector.as_bytes();
    let mut position = 0usize;
    let mut tag = String::new();
    while position < bytes.len() && !matches!(bytes[position], b'#' | b'.' | b':') {
        tag.push(bytes[position] as char);
        position += 1;
    }
    if !tag.is_empty()
        && tag != "*"
        && !element
            .tag
            .eq_ignore_ascii_case(css_unescape_identifier(&tag).as_str())
    {
        return false;
    }

    while position < bytes.len() {
        let marker = bytes[position];
        position += 1;
        let start = position;
        while position < bytes.len() && !matches!(bytes[position], b'#' | b'.' | b':') {
            if bytes[position] == b'\\' && position + 1 < bytes.len() {
                position += 2;
            } else {
                position += 1;
            }
        }
        let value = css_unescape_identifier(&selector[start..position]);
        if value.is_empty() {
            return false;
        }
        match marker {
            b'#' => {
                if element.html_id.as_deref() != Some(value.as_str()) {
                    return false;
                }
            }
            b'.' => {
                if !element.classes.iter().any(|class| class == &value) {
                    return false;
                }
            }
            b':' => {
                if value != "root" {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

pub(super) fn selector_specificity(selector: &str) -> usize {
    let mut score = 0usize;
    for part in parse_selector_parts(selector) {
        let simple = part.simple;
        let bytes = simple.as_bytes();
        let mut position = 0usize;
        let mut has_type = false;
        while position < bytes.len() && !matches!(bytes[position], b'#' | b'.' | b':') {
            if !bytes[position].is_ascii_whitespace() && bytes[position] != b'*' {
                has_type = true;
            }
            position += 1;
        }
        if has_type {
            score += 1;
        }
        while position < bytes.len() {
            match bytes[position] {
                b'#' => score += 100,
                b'.' | b':' => score += 10,
                _ => {}
            }
            position += 1;
        }
    }
    score
}

pub(super) fn escape_css_identifier(value: &str) -> String {
    let mut output = String::new();
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            output.push(ch);
        } else {
            output.push('\\');
            output.push(ch);
        }
    }
    output
}

fn css_unescape_identifier(value: &str) -> String {
    let mut output = String::new();
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(next) = chars.next() {
                output.push(next);
            }
        } else {
            output.push(ch);
        }
    }
    output
}
