use std::{collections::HashMap, ops::Range};

use super::{
    attr_value, find_element, html_spans, parse_ui_document, UiDocumentElement, UiDocumentError,
};

#[path = "style/css_spans.rs"]
mod css_spans;
#[path = "style/selectors.rs"]
mod selectors;

use css_spans::{css_rule_spans, find_matching_css_close_brace};
use selectors::{
    element_path, escape_css_identifier, selector_matches_path, selector_specificity,
    split_selector_list,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiStylesheetRule {
    pub index: usize,
    pub selector: String,
    pub declarations: Vec<UiStylesheetDeclaration>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiStylesheetDeclaration {
    pub index: usize,
    pub property: String,
    pub value: String,
    pub important: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiStyleSourceKind {
    Inline,
    EmbeddedStyle,
    LinkedStylesheet,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiStylesheetSource<'a> {
    pub kind: UiStyleSourceKind,
    pub key: &'a str,
    pub css: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiResolvedStyleProperty {
    pub property: String,
    pub value: String,
    pub source_kind: UiStyleSourceKind,
    pub source_key: String,
    pub selector: String,
    pub rule_index: Option<usize>,
    pub declaration_index: Option<usize>,
    pub important: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiEmbeddedStyleBlock {
    pub index: usize,
    pub css: String,
    pub content_range: Range<usize>,
}

pub fn embedded_style_blocks(markup: &str) -> Vec<UiEmbeddedStyleBlock> {
    let lower = markup.to_ascii_lowercase();
    let mut blocks = Vec::new();
    let mut search_from = 0;
    while let Some(relative_start) = lower[search_from..].find("<style") {
        let tag_start = search_from + relative_start;
        let Some(relative_tag_end) = lower[tag_start..].find('>') else {
            break;
        };
        let content_start = tag_start + relative_tag_end + 1;
        let Some(relative_close) = lower[content_start..].find("</style") else {
            break;
        };
        let content_end = content_start + relative_close;
        blocks.push(UiEmbeddedStyleBlock {
            index: blocks.len(),
            css: markup[content_start..content_end].to_string(),
            content_range: content_start..content_end,
        });
        search_from = content_end;
    }
    blocks
}

pub fn resolve_element_style_properties(
    root: &UiDocumentElement,
    element_id: &str,
    stylesheets: &[UiStylesheetSource<'_>],
) -> Result<Vec<UiResolvedStyleProperty>, UiDocumentError> {
    let path = element_path(root, element_id)
        .ok_or_else(|| UiDocumentError::MissingElement(element_id.to_string()))?;
    let mut order = 0usize;
    let mut candidates: HashMap<String, StyleCandidate> = HashMap::new();

    for source in stylesheets {
        for rule in stylesheet_rules(source.css) {
            let mut matched_selector = None;
            let mut matched_specificity = 0usize;
            for selector in split_selector_list(&rule.selector) {
                let selector = selector.trim();
                if selector.is_empty() {
                    continue;
                }
                if selector_matches_path(selector, &path) {
                    matched_specificity = matched_specificity.max(selector_specificity(selector));
                    matched_selector = Some(selector.to_string());
                }
            }
            let Some(selector) = matched_selector else {
                order = order.saturating_add(1);
                continue;
            };

            for declaration in rule.declarations {
                let value = declaration.value.trim().to_string();
                let candidate = StyleCandidate {
                    value: strip_important(&value).trim().to_string(),
                    source_kind: source.kind,
                    source_key: source.key.to_string(),
                    selector: selector.clone(),
                    rule_index: Some(rule.index),
                    declaration_index: Some(declaration.index),
                    important: declaration.important,
                    specificity: matched_specificity,
                    order,
                };
                set_style_candidate(&mut candidates, declaration.property, candidate);
            }
            order = order.saturating_add(1);
        }
    }

    if let Some(inline_style) = path
        .last()
        .and_then(|element| element.inline_style.as_deref())
    {
        for (index, declaration) in inline_style_declarations(inline_style)
            .into_iter()
            .enumerate()
        {
            let candidate = StyleCandidate {
                value: strip_important(&declaration.value).trim().to_string(),
                source_kind: UiStyleSourceKind::Inline,
                source_key: String::new(),
                selector: "style attribute".to_string(),
                rule_index: None,
                declaration_index: Some(index),
                important: css_value_is_important(&declaration.value),
                specificity: 10_000,
                order: usize::MAX,
            };
            set_style_candidate(&mut candidates, declaration.property, candidate);
        }
    }

    let mut properties = candidates
        .into_iter()
        .map(|(property, candidate)| UiResolvedStyleProperty {
            property,
            value: candidate.value,
            source_kind: candidate.source_kind,
            source_key: candidate.source_key,
            selector: candidate.selector,
            rule_index: candidate.rule_index,
            declaration_index: candidate.declaration_index,
            important: candidate.important,
        })
        .collect::<Vec<_>>();
    properties.sort_by(|a, b| a.property.cmp(&b.property));
    Ok(properties)
}

pub fn css_selector_for_element(
    root: &UiDocumentElement,
    element_id: &str,
) -> Result<String, UiDocumentError> {
    let element = find_element(root, element_id)
        .ok_or_else(|| UiDocumentError::MissingElement(element_id.to_string()))?;
    let id = attr_value(element, "id")
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| UiDocumentError::MissingCssTargetId {
            element: element_id.to_string(),
        })?;
    Ok(format!("#{}", escape_css_identifier(&id)))
}

pub fn set_stylesheet_property(
    css: &str,
    selector: &str,
    property: &str,
    value: &str,
) -> Result<String, UiDocumentError> {
    let selector = selector.trim();
    if selector.is_empty() {
        return Err(UiDocumentError::EmptyStylesheetSelector);
    }
    let property = validate_stylesheet_property(property)?;
    let value = value.trim();
    if value.is_empty() {
        return Err(UiDocumentError::EmptyStylesheetDeclarationValue);
    }

    let spans = css_rule_spans(css);
    for span in &spans {
        let existing_selector = css[span.selector_range.clone()].trim();
        if existing_selector != selector {
            continue;
        }
        for declaration in &span.declarations {
            if css[declaration.property_range.clone()]
                .trim()
                .eq_ignore_ascii_case(property)
            {
                return Ok(replace_range(css, declaration.value_range.clone(), value));
            }
        }
        let insert_at = find_matching_css_close_brace(css, span.selector_range.end)
            .unwrap_or(span.selector_range.end);
        let indent = declaration_indent(css, insert_at);
        let insertion = format!("{indent}{property}: {value};\n");
        let mut next = String::with_capacity(css.len() + insertion.len());
        next.push_str(&css[..insert_at]);
        next.push_str(&insertion);
        next.push_str(&css[insert_at..]);
        return Ok(next);
    }

    let separator = if css.trim().is_empty() {
        ""
    } else if css.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    Ok(format!(
        "{css}{separator}{selector} {{\n  {property}: {value};\n}}\n"
    ))
}

pub fn set_inline_style_property(
    markup: &str,
    element_id: &str,
    property: &str,
    value: &str,
) -> Result<String, UiDocumentError> {
    let property = validate_stylesheet_property(property)?;
    let value = value.trim();
    if value.is_empty() {
        return Err(UiDocumentError::EmptyStylesheetDeclarationValue);
    }
    let root = parse_ui_document(markup)?;
    let element = find_element(&root, element_id)
        .ok_or_else(|| UiDocumentError::MissingElement(element_id.to_string()))?;
    let current = attr_value(element, "style").unwrap_or_default();
    let next = set_inline_style_value(&current, property, value);
    // Splice the new `style` attribute in place so the surrounding markup —
    // doctype, comments, and untouched `<style>` blocks — survives verbatim.
    Ok(html_spans::set_attribute(
        markup, element_id, "style", &next,
    )?)
}

pub fn stylesheet_rules(css: &str) -> Vec<UiStylesheetRule> {
    css_rule_spans(css)
        .into_iter()
        .enumerate()
        .map(|(index, span)| UiStylesheetRule {
            index,
            selector: css[span.selector_range].trim().to_string(),
            declarations: span
                .declarations
                .into_iter()
                .enumerate()
                .map(|(index, declaration)| {
                    let value = css[declaration.value_range.clone()].trim().to_string();
                    UiStylesheetDeclaration {
                        index,
                        property: css[declaration.property_range].trim().to_string(),
                        important: css_value_is_important(&value),
                        value,
                    }
                })
                .collect(),
        })
        .collect()
}

pub fn edit_stylesheet_field(
    css: &str,
    field: &str,
    value: &str,
) -> Result<String, UiDocumentError> {
    let spans = css_rule_spans(css);
    if let Some(rule_index) = field.strip_prefix("selector:") {
        let rule_index = parse_stylesheet_index(field, rule_index)?;
        let Some(rule) = spans.get(rule_index) else {
            return Err(UiDocumentError::MissingStylesheetRule(rule_index));
        };
        let value = value.trim();
        if value.is_empty() {
            return Err(UiDocumentError::EmptyStylesheetSelector);
        }
        return Ok(replace_range(css, rule.selector_range.clone(), value));
    }

    if let Some(rest) = field.strip_prefix("decl:") {
        let mut parts = rest.split(':');
        let rule_index = parts
            .next()
            .ok_or_else(|| UiDocumentError::UnsupportedStylesheetField(field.to_string()))
            .and_then(|part| parse_stylesheet_index(field, part))?;
        let declaration_index = parts
            .next()
            .ok_or_else(|| UiDocumentError::UnsupportedStylesheetField(field.to_string()))
            .and_then(|part| parse_stylesheet_index(field, part))?;
        if parts.next().is_some() {
            return Err(UiDocumentError::UnsupportedStylesheetField(
                field.to_string(),
            ));
        }
        let Some(rule) = spans.get(rule_index) else {
            return Err(UiDocumentError::MissingStylesheetRule(rule_index));
        };
        let Some(declaration) = rule.declarations.get(declaration_index) else {
            return Err(UiDocumentError::MissingStylesheetDeclaration {
                rule: rule_index,
                declaration: declaration_index,
            });
        };
        let value = value.trim();
        if value.is_empty() {
            return Err(UiDocumentError::EmptyStylesheetDeclarationValue);
        }
        return Ok(replace_range(css, declaration.value_range.clone(), value));
    }

    Err(UiDocumentError::UnsupportedStylesheetField(
        field.to_string(),
    ))
}

#[derive(Clone, Debug)]
struct StyleCandidate {
    value: String,
    source_kind: UiStyleSourceKind,
    source_key: String,
    selector: String,
    rule_index: Option<usize>,
    declaration_index: Option<usize>,
    important: bool,
    specificity: usize,
    order: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct InlineDeclaration {
    property: String,
    value: String,
}

fn set_style_candidate(
    candidates: &mut HashMap<String, StyleCandidate>,
    property: String,
    candidate: StyleCandidate,
) {
    if !candidates
        .get(&property)
        .is_some_and(|existing| style_candidate_wins(existing, &candidate))
    {
        candidates.insert(property, candidate);
    }
}

fn style_candidate_wins(existing: &StyleCandidate, candidate: &StyleCandidate) -> bool {
    if existing.important != candidate.important {
        return existing.important;
    }
    if existing.specificity != candidate.specificity {
        return existing.specificity > candidate.specificity;
    }
    existing.order > candidate.order
}

fn inline_style_declarations(style: &str) -> Vec<InlineDeclaration> {
    split_css_top_level(style, ';')
        .into_iter()
        .filter_map(|declaration| {
            let colon = declaration.find(':')?;
            let property = declaration[..colon].trim();
            let value = declaration[colon + 1..].trim();
            if property.is_empty() || value.is_empty() {
                return None;
            }
            Some(InlineDeclaration {
                property: property.to_string(),
                value: value.to_string(),
            })
        })
        .collect()
}

fn set_inline_style_value(style: &str, property: &str, value: &str) -> String {
    let mut declarations = inline_style_declarations(style);
    if let Some(existing) = declarations
        .iter_mut()
        .find(|declaration| declaration.property.eq_ignore_ascii_case(property))
    {
        existing.value = value.to_string();
    } else {
        declarations.push(InlineDeclaration {
            property: property.to_string(),
            value: value.to_string(),
        });
    }
    declarations
        .into_iter()
        .map(|declaration| format!("{}: {};", declaration.property, declaration.value))
        .collect::<Vec<_>>()
        .join(" ")
}

fn split_css_top_level(source: &str, delimiter: char) -> Vec<String> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut quote = None;
    let mut paren_depth = 0usize;
    let mut bracket_depth = 0usize;
    let bytes = source.as_bytes();
    let delimiter = delimiter as u8;
    let mut position = 0usize;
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
            b'(' => paren_depth += 1,
            b')' => paren_depth = paren_depth.saturating_sub(1),
            b'[' => bracket_depth += 1,
            b']' => bracket_depth = bracket_depth.saturating_sub(1),
            byte if byte == delimiter && paren_depth == 0 && bracket_depth == 0 => {
                parts.push(source[start..position].to_string());
                start = position + 1;
            }
            _ => {}
        }
        position += 1;
    }
    parts.push(source[start..].to_string());
    parts
}

fn strip_important(value: &str) -> &str {
    let trimmed = value.trim();
    trimmed
        .strip_suffix("!important")
        .map(str::trim_end)
        .unwrap_or(trimmed)
}

fn validate_stylesheet_property(property: &str) -> Result<&str, UiDocumentError> {
    let property = property.trim();
    if property.is_empty() {
        return Err(UiDocumentError::EmptyStylesheetProperty);
    }
    if !property
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        || property.starts_with('-')
        || property.ends_with('-')
    {
        return Err(UiDocumentError::UnsupportedStylesheetField(
            property.to_string(),
        ));
    }
    Ok(property)
}

fn declaration_indent(css: &str, close_brace: usize) -> String {
    let line_start = css[..close_brace]
        .rfind('\n')
        .map(|index| index + 1)
        .unwrap_or(0);
    let current_indent = css[line_start..close_brace]
        .chars()
        .take_while(|ch| ch.is_whitespace())
        .collect::<String>();
    format!("{current_indent}  ")
}

fn css_value_is_important(value: &str) -> bool {
    value
        .split_whitespace()
        .last()
        .is_some_and(|part| part.eq_ignore_ascii_case("!important"))
}

fn parse_stylesheet_index(field: &str, value: &str) -> Result<usize, UiDocumentError> {
    value
        .parse()
        .map_err(|_| UiDocumentError::UnsupportedStylesheetField(field.to_string()))
}

fn replace_range(source: &str, range: Range<usize>, value: &str) -> String {
    let mut next = String::with_capacity(source.len() - (range.end - range.start) + value.len());
    next.push_str(&source[..range.start]);
    next.push_str(value);
    next.push_str(&source[range.end..]);
    next
}
