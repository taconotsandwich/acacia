use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

pub const UI_ELEMENT_ID_ATTR: &str = "data-acacia-id";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiDocumentElement {
    pub id: String,
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub text: String,
    pub children: Vec<UiDocumentElement>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiDocumentOutlineRow {
    pub id: String,
    pub tag: String,
    pub label: String,
    pub depth: i32,
    pub text: String,
    pub classes: String,
    pub inline_style: String,
    pub has_children: bool,
}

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

#[derive(Clone, Debug, PartialEq, Eq)]
struct CssRuleSpan {
    selector_range: Range<usize>,
    declarations: Vec<CssDeclarationSpan>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CssDeclarationSpan {
    property_range: Range<usize>,
    value_range: Range<usize>,
}

#[derive(Debug, thiserror::Error)]
pub enum UiDocumentError {
    #[error("failed to parse UI document: {0}")]
    Parse(String),
    #[error("UI document has no root element")]
    MissingRoot,
    #[error("UI document has multiple root elements")]
    MultipleRoots,
    #[error("UI document root must be <html>, got <{0}>")]
    InvalidRoot(String),
    #[error("UI HTML document must contain a body element")]
    MissingBody,
    #[error("UI element <{tag}> is missing required data-acacia-id")]
    MissingElementId { tag: String },
    #[error("UI element id '{0}' appears more than once")]
    DuplicateElementId(String),
    #[error("UI element '{0}' does not exist")]
    MissingElement(String),
    #[error("unsupported UI element field '{0}'")]
    UnsupportedField(String),
    #[error("unsupported UI element template '{0}'")]
    UnsupportedTemplate(String),
    #[error("stylesheet rule {0} does not exist")]
    MissingStylesheetRule(usize),
    #[error("stylesheet declaration {declaration} does not exist in rule {rule}")]
    MissingStylesheetDeclaration { rule: usize, declaration: usize },
    #[error("unsupported stylesheet field '{0}'")]
    UnsupportedStylesheetField(String),
    #[error("stylesheet selector cannot be empty")]
    EmptyStylesheetSelector,
    #[error("stylesheet property cannot be empty")]
    EmptyStylesheetProperty,
    #[error("stylesheet declaration value cannot be empty")]
    EmptyStylesheetDeclarationValue,
    #[error("UI element '{element}' cannot be targeted by CSS because it has no id attribute")]
    MissingCssTargetId { element: String },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UiElementTemplate {
    Panel,
    Label,
    Button,
    Image,
    Video,
}

impl UiElementTemplate {
    pub fn from_key(key: &str) -> Result<Self, UiDocumentError> {
        match key {
            "panel" => Ok(Self::Panel),
            "label" => Ok(Self::Label),
            "button" => Ok(Self::Button),
            "image" => Ok(Self::Image),
            "video" => Ok(Self::Video),
            other => Err(UiDocumentError::UnsupportedTemplate(other.to_string())),
        }
    }

    fn id_base(self) -> &'static str {
        match self {
            Self::Panel => "panel",
            Self::Label => "label",
            Self::Button => "button",
            Self::Image => "image",
            Self::Video => "video",
        }
    }

    fn tag(self) -> &'static str {
        match self {
            Self::Panel => "panel",
            Self::Label => "label",
            Self::Button => "button",
            Self::Image => "div",
            // Matches the runtime `<video>` element parsed by
            // `acacia_video::ui::ui_video_system` (tag `video`, `src` attribute).
            Self::Video => "video",
        }
    }

    fn class_name(self) -> &'static str {
        match self {
            Self::Panel => "acacia-ui-panel",
            Self::Label => "acacia-ui-label",
            Self::Button => "acacia-ui-button",
            Self::Image => "acacia-ui-image",
            Self::Video => "acacia-ui-video",
        }
    }

    fn text(self) -> &'static str {
        match self {
            Self::Panel => "",
            Self::Label => "Label",
            Self::Button => "Button",
            Self::Image => "",
            Self::Video => "",
        }
    }

    fn css(self) -> &'static str {
        match self {
            Self::Panel => {
                ".acacia-ui-panel { display: flex; flex-direction: column; gap: 8px; padding: 12px; background-color: rgba(20, 20, 20, 0.78); border-width: 1px; border-color: rgba(255, 255, 255, 0.18); border-radius: 4px; }\n"
            }
            Self::Label => ".acacia-ui-label { color: #ffffff; font-size: 16px; }\n",
            Self::Button => {
                ".acacia-ui-button { min-width: 96px; min-height: 32px; padding: 6px 12px; background-color: #2f6fed; color: #ffffff; border-width: 1px; border-color: #7fb0ff; border-radius: 4px; text-align: center; cursor: pointer; }\n"
            }
            Self::Image => {
                ".acacia-ui-image { width: 96px; height: 96px; background-color: rgba(255, 255, 255, 0.12); background-size: contain; background-position: center; background-repeat: no-repeat; }\n"
            }
            // A visible placeholder box before a `src` is set in the inspector
            // (the runtime fills it with the decoded frame once `src` resolves).
            Self::Video => {
                ".acacia-ui-video { width: 320px; height: 180px; background-color: #000000; border-width: 1px; border-color: rgba(255, 255, 255, 0.18); }\n"
            }
        }
    }
}

pub fn parse_ui_document(markup: &str) -> Result<UiDocumentElement, UiDocumentError> {
    let mut reader = Reader::from_str(markup);
    reader.config_mut().trim_text(true);
    let mut stack: Vec<UiDocumentElement> = Vec::new();
    let mut root: Option<UiDocumentElement> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(start)) => {
                stack.push(element_from_start(&start)?);
            }
            Ok(Event::Empty(start)) => {
                attach_element(&mut stack, &mut root, element_from_start(&start)?)?;
            }
            Ok(Event::Text(text)) => {
                if let Some(current) = stack.last_mut() {
                    let decoded = text
                        .decode()
                        .map_err(|err| UiDocumentError::Parse(err.to_string()))?;
                    let trimmed = decoded.trim();
                    if !trimmed.is_empty() {
                        if !current.text.is_empty() {
                            current.text.push(' ');
                        }
                        current.text.push_str(trimmed);
                    }
                }
            }
            Ok(Event::End(_)) => {
                let Some(element) = stack.pop() else {
                    return Err(UiDocumentError::Parse("unexpected closing tag".to_string()));
                };
                attach_element(&mut stack, &mut root, element)?;
            }
            Ok(Event::Eof) => break,
            Ok(Event::Decl(_))
            | Ok(Event::PI(_))
            | Ok(Event::DocType(_))
            | Ok(Event::Comment(_))
            | Ok(Event::CData(_))
            | Ok(Event::GeneralRef(_)) => {}
            Err(err) => return Err(UiDocumentError::Parse(err.to_string())),
        }
    }

    if !stack.is_empty() {
        return Err(UiDocumentError::Parse("unclosed element".to_string()));
    }
    let root = root.ok_or(UiDocumentError::MissingRoot)?;
    if !is_html_tag(&root.tag) {
        return Err(UiDocumentError::InvalidRoot(root.tag.clone()));
    }
    if document_body(&root).is_none() {
        return Err(UiDocumentError::MissingBody);
    }
    validate_ids(&root)?;
    Ok(root)
}

pub fn outline_rows(root: &UiDocumentElement) -> Vec<UiDocumentOutlineRow> {
    let mut rows = Vec::new();
    if let Some(body) = document_body(root) {
        for child in &body.children {
            push_outline_row(child, 0, &mut rows);
        }
    }
    rows
}

pub fn linked_stylesheet_hrefs(markup: &str) -> Result<Vec<String>, UiDocumentError> {
    let mut reader = Reader::from_str(markup);
    reader.config_mut().trim_text(false);
    let mut hrefs = Vec::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(start)) | Ok(Event::Empty(start)) => {
                if start_name_eq(&start, "link")
                    && start_attr_value(&start, "rel")?
                        .is_some_and(|value| value.eq_ignore_ascii_case("stylesheet"))
                {
                    if let Some(href) = start_attr_value(&start, "href")? {
                        let href = href.trim();
                        if !href.is_empty() {
                            hrefs.push(href.to_string());
                        }
                    }
                }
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
            Err(err) => return Err(UiDocumentError::Parse(err.to_string())),
        }
    }

    Ok(hrefs)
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
    let mut root = parse_ui_document(markup)?;
    let element = find_element_mut(&mut root, element_id)
        .ok_or_else(|| UiDocumentError::MissingElement(element_id.to_string()))?;
    let current = attr_value(element, "style").unwrap_or_default();
    let next = set_inline_style_value(&current, property, value);
    set_attr(element, "style", &next);
    validate_ids(&root)?;
    Ok(serialize_ui_document(&root))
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

pub fn edit_ui_element_field(
    markup: &str,
    element_id: &str,
    field: &str,
    value: &str,
) -> Result<String, UiDocumentError> {
    let mut root = parse_ui_document(markup)?;
    let element = find_element_mut(&mut root, element_id)
        .ok_or_else(|| UiDocumentError::MissingElement(element_id.to_string()))?;
    match field {
        "text" => element.text = value.to_string(),
        "class" => set_attr(element, "class", value),
        "style" => set_attr(element, "style", value),
        attr if attr.starts_with("attr:") => {
            let name = &attr["attr:".len()..];
            if !is_editable_attr_name(name) {
                return Err(UiDocumentError::UnsupportedField(field.to_string()));
            }
            set_attr(element, name, value);
        }
        _ => return Err(UiDocumentError::UnsupportedField(field.to_string())),
    }
    validate_ids(&root)?;
    Ok(serialize_ui_document(&root))
}

pub fn insert_ui_element_template(
    markup: &str,
    parent_element_id: &str,
    template_key: &str,
) -> Result<(String, String), UiDocumentError> {
    let template = UiElementTemplate::from_key(template_key)?;
    let mut root = parse_ui_document(markup)?;
    let new_id = next_template_element_id(&root, template.id_base());
    ensure_template_styles(&mut root, template);
    let element = template_element(template, &new_id);

    if parent_element_id.trim().is_empty() {
        let body = document_body_mut(&mut root).ok_or(UiDocumentError::MissingBody)?;
        body.children.push(element);
    } else {
        let parent = find_element_mut(&mut root, parent_element_id)
            .ok_or_else(|| UiDocumentError::MissingElement(parent_element_id.to_string()))?;
        parent.children.push(element);
    }

    validate_ids(&root)?;
    Ok((serialize_ui_document(&root), new_id))
}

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
            Err(err) => return Err(UiDocumentError::Parse(err.to_string())),
        }
    }

    if insertions.is_empty() {
        parse_ui_document(markup)?;
        return Ok((markup.to_string(), 0));
    }

    let mut updated = markup.to_string();
    for (offset, attr) in insertions.iter().rev() {
        updated.insert_str(*offset, attr);
    }
    parse_ui_document(&updated)?;
    Ok((updated, insertions.len()))
}

pub fn serialize_ui_document(root: &UiDocumentElement) -> String {
    let mut out = String::new();
    write_element(root, 0, &mut out);
    out
}

fn element_from_start(start: &BytesStart<'_>) -> Result<UiDocumentElement, UiDocumentError> {
    let tag = String::from_utf8_lossy(start.name().as_ref()).into_owned();
    let mut attrs = Vec::new();
    let mut id = String::new();
    for attr in start.attributes() {
        let attr = attr.map_err(|err| UiDocumentError::Parse(err.to_string()))?;
        let key = String::from_utf8_lossy(attr.key.as_ref()).into_owned();
        let value = attr
            .unescape_value()
            .map_err(|err| UiDocumentError::Parse(err.to_string()))?
            .into_owned();
        if key == UI_ELEMENT_ID_ATTR {
            id = value.clone();
        }
        attrs.push((key, value));
    }
    if id.is_empty() {
        return Ok(UiDocumentElement {
            id,
            tag,
            attrs,
            text: String::new(),
            children: Vec::new(),
        });
    }
    Ok(UiDocumentElement {
        id,
        tag,
        attrs,
        text: String::new(),
        children: Vec::new(),
    })
}

fn start_name_eq(start: &BytesStart<'_>, name: &str) -> bool {
    start.name().as_ref().eq_ignore_ascii_case(name.as_bytes())
}

fn start_attr_value(start: &BytesStart<'_>, name: &str) -> Result<Option<String>, UiDocumentError> {
    for attr in start.attributes() {
        let attr = attr.map_err(|err| UiDocumentError::Parse(err.to_string()))?;
        if attr.key.as_ref().eq_ignore_ascii_case(name.as_bytes()) {
            return attr
                .unescape_value()
                .map(|value| Some(value.into_owned()))
                .map_err(|err| UiDocumentError::Parse(err.to_string()));
        }
    }
    Ok(None)
}

fn attach_element(
    stack: &mut [UiDocumentElement],
    root: &mut Option<UiDocumentElement>,
    element: UiDocumentElement,
) -> Result<(), UiDocumentError> {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(element);
        return Ok(());
    }
    if root.is_some() {
        return Err(UiDocumentError::MultipleRoots);
    }
    *root = Some(element);
    Ok(())
}

fn validate_ids(root: &UiDocumentElement) -> Result<(), UiDocumentError> {
    let mut ids = HashSet::new();
    validate_ids_inner(root, &mut ids)
}

fn validate_ids_inner(
    element: &UiDocumentElement,
    ids: &mut HashSet<String>,
) -> Result<(), UiDocumentError> {
    if element.id.is_empty() && is_authored_ui_tag(&element.tag) {
        return Err(UiDocumentError::MissingElementId {
            tag: element.tag.clone(),
        });
    }
    if !element.id.is_empty() && !ids.insert(element.id.clone()) {
        return Err(UiDocumentError::DuplicateElementId(element.id.clone()));
    }
    for child in &element.children {
        validate_ids_inner(child, ids)?;
    }
    Ok(())
}

fn push_outline_row(element: &UiDocumentElement, depth: i32, rows: &mut Vec<UiDocumentOutlineRow>) {
    if !is_authored_ui_tag(&element.tag) {
        for child in &element.children {
            push_outline_row(child, depth, rows);
        }
        return;
    }
    let classes = attr_value(element, "class").unwrap_or_default();
    let inline_style = attr_value(element, "style").unwrap_or_default();
    rows.push(UiDocumentOutlineRow {
        id: element.id.clone(),
        tag: element.tag.clone(),
        label: element_label(element),
        depth,
        text: element.text.clone(),
        classes,
        inline_style,
        has_children: !element.children.is_empty(),
    });
    for child in &element.children {
        push_outline_row(child, depth + 1, rows);
    }
}

fn element_label(element: &UiDocumentElement) -> String {
    let classes = attr_value(element, "class").unwrap_or_default();
    if classes.is_empty() {
        element.tag.clone()
    } else {
        format!("{}.{}", element.tag, classes.replace(' ', "."))
    }
}

fn document_body(element: &UiDocumentElement) -> Option<&UiDocumentElement> {
    element
        .children
        .iter()
        .find(|child| is_body_tag(&child.tag))
}

fn document_body_mut(element: &mut UiDocumentElement) -> Option<&mut UiDocumentElement> {
    element
        .children
        .iter_mut()
        .find(|child| is_body_tag(&child.tag))
}

fn is_authored_ui_tag(tag: &str) -> bool {
    !matches!(
        tag.to_ascii_lowercase().as_str(),
        "html" | "head" | "body" | "style" | "link"
    )
}

fn is_html_tag(tag: &str) -> bool {
    tag.eq_ignore_ascii_case("html")
}

fn is_body_tag(tag: &str) -> bool {
    tag.eq_ignore_ascii_case("body")
}

fn attr_value(element: &UiDocumentElement, name: &str) -> Option<String> {
    element
        .attrs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.clone())
}

fn find_element<'a>(
    element: &'a UiDocumentElement,
    element_id: &str,
) -> Option<&'a UiDocumentElement> {
    if element.id == element_id {
        return Some(element);
    }
    for child in &element.children {
        if let Some(found) = find_element(child, element_id) {
            return Some(found);
        }
    }
    None
}

fn set_attr(element: &mut UiDocumentElement, name: &str, value: &str) {
    if let Some((_, existing)) = element.attrs.iter_mut().find(|(key, _)| key == name) {
        if value.is_empty() {
            element.attrs.retain(|(key, _)| key != name);
        } else {
            *existing = value.to_string();
        }
        return;
    }
    if !value.is_empty() {
        element.attrs.push((name.to_string(), value.to_string()));
    }
}

fn is_editable_attr_name(name: &str) -> bool {
    !name.is_empty()
        && name != UI_ELEMENT_ID_ATTR
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b':' | b'.'))
}

fn find_element_mut<'a>(
    element: &'a mut UiDocumentElement,
    element_id: &str,
) -> Option<&'a mut UiDocumentElement> {
    if element.id == element_id {
        return Some(element);
    }
    for child in &mut element.children {
        if let Some(found) = find_element_mut(child, element_id) {
            return Some(found);
        }
    }
    None
}

fn next_template_element_id(root: &UiDocumentElement, base: &str) -> String {
    let mut ids = HashSet::new();
    collect_element_ids(root, &mut ids);
    if !ids.contains(base) {
        return base.to_string();
    }
    for index in 2.. {
        let candidate = format!("{base}-{index}");
        if !ids.contains(candidate.as_str()) {
            return candidate;
        }
    }
    unreachable!("unbounded id suffix search should always find a free id")
}

fn collect_element_ids(element: &UiDocumentElement, ids: &mut HashSet<String>) {
    if !element.id.is_empty() {
        ids.insert(element.id.clone());
    }
    for child in &element.children {
        collect_element_ids(child, ids);
    }
}

fn queue_missing_authoring_id(
    markup: &str,
    start: &BytesStart<'_>,
    end_position: u64,
    used_ids: &mut HashSet<String>,
    insertions: &mut Vec<(usize, String)>,
) -> Result<(), UiDocumentError> {
    let tag = String::from_utf8_lossy(start.name().as_ref()).into_owned();
    if !is_authored_ui_tag(&tag) {
        return Ok(());
    }

    let mut authored_id = None;
    let mut html_id = None;
    for attr in start.attributes() {
        let attr = attr.map_err(|err| UiDocumentError::Parse(err.to_string()))?;
        let key = String::from_utf8_lossy(attr.key.as_ref()).into_owned();
        let value = attr
            .unescape_value()
            .map_err(|err| UiDocumentError::Parse(err.to_string()))?
            .into_owned();
        match key.as_str() {
            UI_ELEMENT_ID_ATTR => authored_id = Some(value),
            "id" => html_id = Some(value),
            _ => {}
        }
    }

    if let Some(id) = authored_id {
        if id.is_empty() {
            return Err(UiDocumentError::MissingElementId { tag });
        }
        if !used_ids.insert(id.clone()) {
            return Err(UiDocumentError::DuplicateElementId(id));
        }
        return Ok(());
    }

    let id = next_prepared_authoring_id(&tag, html_id.as_deref(), used_ids);
    used_ids.insert(id.clone());
    let offset = authoring_id_insert_offset(markup, end_position)?;
    insertions.push((
        offset,
        format!(" {UI_ELEMENT_ID_ATTR}=\"{}\"", escape_attr(&id)),
    ));
    Ok(())
}

fn authoring_id_insert_offset(markup: &str, end_position: u64) -> Result<usize, UiDocumentError> {
    let bytes = markup.as_bytes();
    let gt = end_position
        .checked_sub(1)
        .map(|pos| pos as usize)
        .filter(|pos| *pos < bytes.len() && bytes[*pos] == b'>')
        .ok_or_else(|| UiDocumentError::Parse("invalid element end position".to_string()))?;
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

fn normalize_authoring_id_base(value: &str) -> String {
    let mut output = String::new();
    let mut last_was_separator = false;
    for ch in value.trim().chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | ':' | '.') {
            output.push(ch);
            last_was_separator = false;
        } else if !last_was_separator {
            output.push('-');
            last_was_separator = true;
        }
    }
    let trimmed = output.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "element".to_string()
    } else {
        trimmed
    }
}

fn template_element(template: UiElementTemplate, id: &str) -> UiDocumentElement {
    UiDocumentElement {
        id: id.to_string(),
        tag: template.tag().to_string(),
        attrs: vec![
            (UI_ELEMENT_ID_ATTR.to_string(), id.to_string()),
            ("id".to_string(), id.to_string()),
            ("class".to_string(), template.class_name().to_string()),
        ],
        text: template.text().to_string(),
        children: Vec::new(),
    }
}

fn ensure_template_styles(root: &mut UiDocumentElement, template: UiElementTemplate) {
    let css = template.css();
    let head = ensure_head_element(root);
    let style = ensure_style_element(head);
    if !style.text.contains(template.class_name()) {
        if !style.text.trim().is_empty() {
            style.text.push('\n');
        }
        style.text.push_str(css);
    }
}

fn ensure_head_element(root: &mut UiDocumentElement) -> &mut UiDocumentElement {
    let index = root
        .children
        .iter()
        .position(|child| child.tag.eq_ignore_ascii_case("head"))
        .unwrap_or_else(|| {
            root.children.insert(0, shell_element("head"));
            0
        });
    &mut root.children[index]
}

fn ensure_style_element(head: &mut UiDocumentElement) -> &mut UiDocumentElement {
    let index = head
        .children
        .iter()
        .position(|child| child.tag.eq_ignore_ascii_case("style"))
        .unwrap_or_else(|| {
            head.children.push(shell_element("style"));
            head.children.len() - 1
        });
    &mut head.children[index]
}

fn shell_element(tag: &str) -> UiDocumentElement {
    UiDocumentElement {
        id: String::new(),
        tag: tag.to_string(),
        attrs: Vec::new(),
        text: String::new(),
        children: Vec::new(),
    }
}

fn write_element(element: &UiDocumentElement, depth: usize, out: &mut String) {
    let indent = "  ".repeat(depth);
    out.push_str(&indent);
    out.push('<');
    out.push_str(&element.tag);
    for (key, value) in &element.attrs {
        out.push(' ');
        out.push_str(key);
        out.push_str("=\"");
        out.push_str(&escape_xml(value));
        out.push('"');
    }
    if element.children.is_empty() && element.text.is_empty() {
        out.push_str("></");
        out.push_str(&element.tag);
        out.push_str(">\n");
        return;
    }
    out.push('>');
    if !element.text.is_empty() {
        if element.tag.eq_ignore_ascii_case("style") && element.text.contains('\n') {
            out.push('\n');
            for line in element.text.lines() {
                if line.trim().is_empty() {
                    continue;
                }
                out.push_str(&"  ".repeat(depth + 1));
                out.push_str(&escape_xml(line.trim()));
                out.push('\n');
            }
            out.push_str(&indent);
        } else {
            out.push_str(&escape_xml(&element.text));
        }
    }
    if !element.children.is_empty() {
        out.push('\n');
        for child in &element.children {
            write_element(child, depth + 1, out);
        }
        out.push_str(&indent);
    }
    out.push_str("</");
    out.push_str(&element.tag);
    out.push_str(">\n");
}

fn escape_xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn escape_attr(value: &str) -> String {
    escape_xml(value)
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

#[derive(Clone, Debug)]
struct StyleMatchElement {
    tag: String,
    html_id: Option<String>,
    classes: Vec<String>,
    inline_style: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct InlineDeclaration {
    property: String,
    value: String,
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

fn element_path(root: &UiDocumentElement, element_id: &str) -> Option<Vec<StyleMatchElement>> {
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

fn split_selector_list(selector: &str) -> Vec<String> {
    split_css_top_level(selector, ',')
}

fn selector_matches_path(selector: &str, path: &[StyleMatchElement]) -> bool {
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

fn selector_specificity(selector: &str) -> usize {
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

fn escape_css_identifier(value: &str) -> String {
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

fn css_rule_spans(css: &str) -> Vec<CssRuleSpan> {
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

fn find_matching_css_close_brace(css: &str, mut position: usize) -> Option<usize> {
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

#[cfg(test)]
mod tests {
    use super::{
        add_missing_authoring_ids, css_selector_for_element, edit_stylesheet_field,
        edit_ui_element_field, embedded_style_blocks, insert_ui_element_template,
        linked_stylesheet_hrefs, outline_rows, parse_ui_document, resolve_element_style_properties,
        serialize_ui_document, set_stylesheet_property, stylesheet_rules, UiStyleSourceKind,
        UiStylesheetSource,
    };

    const MARKUP: &str = r#"<html>
  <head>
    <style>
      #panel { width: 240px; }
    </style>
  </head>
  <body>
    <panel data-acacia-id="panel" id="panel" class="root">
      <label data-acacia-id="title">Title</label>
      <button data-acacia-id="start" class="primary">Start</button>
    </panel>
  </body>
</html>
"#;

    #[test]
    fn parses_stable_ui_outline() {
        let root = parse_ui_document(MARKUP).unwrap();
        let rows = outline_rows(&root);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].id, "panel");
        assert_eq!(rows[0].label, "panel.root");
        assert_eq!(rows[2].text, "Start");
    }

    #[test]
    fn rejects_elements_without_stable_ids() {
        let err =
            parse_ui_document("<html><body><label>Missing</label></body></html>").unwrap_err();
        assert!(err.to_string().contains("data-acacia-id"));
    }

    #[test]
    fn prepares_imported_html_with_explicit_authoring_ids() {
        let markup = r#"<!doctype html>
<html>
<head>
<style>
  #title-screen { background-image: url("project://assets/ui/chrome/title-background.png"); }
</style>
</head>
<body>
  <div id="title-screen">
    <div id="play-button" class="button">PLAY</div>
    <span>Ready</span>
    <div id="play-button"></div>
  </div>
</body>
</html>"#;

        let (prepared, count) = add_missing_authoring_ids(markup).unwrap();

        assert_eq!(count, 4);
        assert!(prepared.starts_with("<!doctype html>"));
        assert!(prepared.contains("url(\"project://assets/ui/chrome/title-background.png\")"));
        assert!(prepared.contains("id=\"title-screen\" data-acacia-id=\"title-screen\""));
        assert!(
            prepared.contains("id=\"play-button\" class=\"button\" data-acacia-id=\"play-button\"")
        );
        assert!(prepared.contains("<span data-acacia-id=\"span\">Ready</span>"));
        assert!(prepared.contains("id=\"play-button\" data-acacia-id=\"play-button-2\""));

        let rows = outline_rows(&parse_ui_document(&prepared).unwrap());
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].id, "title-screen");
        assert_eq!(rows[1].id, "play-button");
        assert_eq!(rows[2].id, "span");
        assert_eq!(rows[3].id, "play-button-2");
    }

    #[test]
    fn prepare_keeps_valid_documents_unchanged() {
        let (prepared, count) = add_missing_authoring_ids(MARKUP).unwrap();

        assert_eq!(count, 0);
        assert_eq!(prepared, MARKUP);
    }

    #[test]
    fn rejects_non_html_roots() {
        let old_root = "ui";
        let markup = format!("<{old_root} data-acacia-id=\"root\"></{old_root}>");
        let err = parse_ui_document(&markup).unwrap_err();
        assert!(err.to_string().contains("root must be <html>"));
    }

    #[test]
    fn edits_text_and_serializes_markup() {
        let edited = edit_ui_element_field(MARKUP, "start", "text", "Play").unwrap();
        assert!(edited.contains(">Play</button>"));
        assert!(edited.contains("data-acacia-id=\"start\""));
        assert!(edited.contains("<html>"));
        assert!(edited.contains("<body>"));
    }

    #[test]
    fn edits_classes_and_preserves_tree() {
        let edited = edit_ui_element_field(MARKUP, "start", "class", "primary wide").unwrap();
        let root = parse_ui_document(&edited).unwrap();
        let rows = outline_rows(&root);
        assert_eq!(rows[2].classes, "primary wide");
    }

    #[test]
    fn edits_explicit_attributes_without_id_aliases() {
        let edited = edit_ui_element_field(MARKUP, "start", "attr:aria-label", "Begin").unwrap();
        assert!(edited.contains("aria-label=\"Begin\""));

        let readonly_id = edit_ui_element_field(MARKUP, "start", "attr:data-acacia-id", "other")
            .unwrap_err()
            .to_string();
        assert!(readonly_id.contains("unsupported"));

        let invalid_name = edit_ui_element_field(MARKUP, "start", "attr:aria label", "Begin")
            .unwrap_err()
            .to_string();
        assert!(invalid_name.contains("unsupported"));
    }

    #[test]
    fn serializes_empty_elements_with_explicit_end_tags() {
        let root =
            parse_ui_document(r#"<html><body><label data-acacia-id="label"/></body></html>"#)
                .unwrap();
        assert!(serialize_ui_document(&root).contains("<label data-acacia-id=\"label\"></label>"));
    }

    #[test]
    fn inserts_button_template_with_explicit_id_and_css() {
        let (edited, inserted_id) = insert_ui_element_template(MARKUP, "panel", "button").unwrap();

        assert_eq!(inserted_id, "button");
        assert!(edited.contains("data-acacia-id=\"button\""));
        assert!(edited.contains("class=\"acacia-ui-button\""));
        assert!(edited.contains(".acacia-ui-button"));
        assert!(edited.contains("    <style>\n      #panel { width: 240px; }\n"));

        let rows = outline_rows(&parse_ui_document(&edited).unwrap());
        let inserted = rows
            .iter()
            .find(|row| row.id == "button")
            .expect("inserted button row");
        assert_eq!(inserted.depth, 1);
        assert_eq!(inserted.text, "Button");
    }

    #[test]
    fn inserts_image_template_with_background_image_css() {
        let (edited, inserted_id) = insert_ui_element_template(MARKUP, "panel", "image").unwrap();

        assert_eq!(inserted_id, "image");
        assert!(edited.contains("data-acacia-id=\"image\""));
        assert!(edited.contains("class=\"acacia-ui-image\""));
        assert!(edited.contains(".acacia-ui-image"));
        assert!(edited.contains("background-size: contain"));

        let rows = outline_rows(&parse_ui_document(&edited).unwrap());
        let inserted = rows
            .iter()
            .find(|row| row.id == "image")
            .expect("inserted image row");
        assert_eq!(inserted.tag, "div");
        assert_eq!(inserted.label, "div.acacia-ui-image");
    }

    #[test]
    fn extracts_linked_stylesheet_hrefs_from_html() {
        let hrefs = linked_stylesheet_hrefs(
            r#"<html><head>
              <link rel="stylesheet" href="theme.css" />
              <link rel="icon" href="ignored.png" />
              <link REL="stylesheet" HREF="layout.css" />
            </head><body></body></html>"#,
        )
        .unwrap();

        assert_eq!(hrefs, vec!["theme.css", "layout.css"]);
    }

    #[test]
    fn parses_stylesheet_rules_for_inspector_rows() {
        let css = r#"
/* keep comment */
.panel, #hud {
  color: white;
  background-image: url("atlas:ui;panel");
}

@media screen {
  .ignored { color: red; }
}

.button {
  border-color: #fff !important
}
"#;

        let rules = stylesheet_rules(css);

        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0].selector, ".panel, #hud");
        assert_eq!(rules[0].declarations[0].property, "color");
        assert_eq!(rules[0].declarations[0].value, "white");
        assert_eq!(rules[0].declarations[1].property, "background-image");
        assert_eq!(rules[0].declarations[1].value, "url(\"atlas:ui;panel\")");
        assert_eq!(rules[1].selector, ".button");
        assert!(rules[1].declarations[0].important);
    }

    #[test]
    fn edits_stylesheet_selector_and_declaration_value() {
        let css = ".panel {\n  color: white;\n  width: 120px;\n}\n";
        let edited = edit_stylesheet_field(css, "selector:0", ".hud-panel").unwrap();
        assert_eq!(
            edited,
            ".hud-panel {\n  color: white;\n  width: 120px;\n}\n"
        );

        let edited = edit_stylesheet_field(&edited, "decl:0:1", "240px").unwrap();
        assert_eq!(
            edited,
            ".hud-panel {\n  color: white;\n  width: 240px;\n}\n"
        );
    }

    #[test]
    fn extracts_embedded_style_blocks_with_source_ranges() {
        let markup =
            "<html><head><style>\n#hud { width: 320px; }\n</style></head><body></body></html>";
        let blocks = embedded_style_blocks(markup);

        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].index, 0);
        assert_eq!(blocks[0].css, "\n#hud { width: 320px; }\n");
        assert_eq!(&markup[blocks[0].content_range.clone()], blocks[0].css);
    }

    #[test]
    fn resolves_selected_element_style_properties_by_specificity_and_order() {
        let root = parse_ui_document(
            r#"<html><body>
              <div id="hud" class="panel" data-acacia-id="hud">
                <button id="start" class="button primary" data-acacia-id="start">Play</button>
              </div>
            </body></html>"#,
        )
        .unwrap();
        let css = r#"
          button { width: 80px; color: white; }
          .panel .button { width: 96px; }
          #start { width: 128px; }
        "#;
        let source = UiStylesheetSource {
            kind: UiStyleSourceKind::EmbeddedStyle,
            key: "style:0",
            css,
        };

        let resolved = resolve_element_style_properties(&root, "start", &[source]).unwrap();
        let width = resolved
            .iter()
            .find(|property| property.property == "width")
            .expect("resolved width");
        let color = resolved
            .iter()
            .find(|property| property.property == "color")
            .expect("resolved color");

        assert_eq!(width.value, "128px");
        assert_eq!(width.selector, "#start");
        assert_eq!(width.rule_index, Some(2));
        assert_eq!(width.declaration_index, Some(0));
        assert_eq!(color.value, "white");
        assert_eq!(css_selector_for_element(&root, "start").unwrap(), "#start");
    }

    #[test]
    fn sets_stylesheet_property_by_selector() {
        let css = "#hud {\n  width: 320px;\n}\n";
        let edited = set_stylesheet_property(css, "#hud", "width", "480px").unwrap();
        assert_eq!(edited, "#hud {\n  width: 480px;\n}\n");

        let edited = set_stylesheet_property(&edited, "#hud", "height", "240px").unwrap();
        assert_eq!(edited, "#hud {\n  width: 480px;\n  height: 240px;\n}\n");

        let edited = set_stylesheet_property(&edited, "#panel", "display", "flex").unwrap();
        assert!(edited.contains("#panel {\n  display: flex;\n}\n"));
    }

    #[test]
    fn inserts_video_template_with_tag_class_and_css() {
        let (edited, inserted_id) = insert_ui_element_template(MARKUP, "panel", "video").unwrap();

        assert_eq!(inserted_id, "video");
        assert!(edited.contains("data-acacia-id=\"video\""));
        // The runtime `<video>` element tag and its authoring class/CSS.
        assert!(edited.contains("<video"));
        assert!(edited.contains("class=\"acacia-ui-video\""));
        assert!(edited.contains(".acacia-ui-video"));

        // The document round-trips and the element shows up in the outline.
        let rows = outline_rows(&parse_ui_document(&edited).unwrap());
        let inserted = rows
            .iter()
            .find(|row| row.id == "video")
            .expect("inserted video row");
        assert_eq!(inserted.depth, 1);

        // A `src` can then be set through the standard attribute-edit path the
        // inspector uses, producing the runtime-resolvable `<video src=...>`.
        let with_src =
            edit_ui_element_field(&edited, "video", "attr:src", "clips/intro.gif").unwrap();
        assert!(with_src.contains("src=\"clips/intro.gif\""));
    }

    #[test]
    fn inserts_body_level_template_when_parent_is_empty() {
        let (edited, inserted_id) = insert_ui_element_template(MARKUP, "", "panel").unwrap();

        assert_eq!(inserted_id, "panel-2");
        let rows = outline_rows(&parse_ui_document(&edited).unwrap());
        let inserted = rows
            .iter()
            .find(|row| row.id == "panel-2")
            .expect("inserted panel row");
        assert_eq!(inserted.depth, 0);
    }

    #[test]
    fn rejects_unknown_template_key() {
        let err = insert_ui_element_template(MARKUP, "panel", "slider")
            .unwrap_err()
            .to_string();
        assert!(err.contains("unsupported UI element template"));
    }
}
