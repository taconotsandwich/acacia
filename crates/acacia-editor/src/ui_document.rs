use std::collections::HashSet;

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

pub const UI_ELEMENT_ID_ATTR: &str = "data-acacia-id";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiDocumentElement {
    pub id: String,
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub content: Vec<UiDocumentContent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiDocumentContent {
    Text(String),
    Element(UiDocumentElement),
}

impl UiDocumentElement {
    pub fn element_children(&self) -> impl Iterator<Item = &UiDocumentElement> {
        self.content.iter().filter_map(|content| match content {
            UiDocumentContent::Element(element) => Some(element),
            UiDocumentContent::Text(_) => None,
        })
    }

    pub fn direct_text_content(&self) -> String {
        self.content
            .iter()
            .filter_map(|content| match content {
                UiDocumentContent::Text(text) => Some(text.as_str()),
                UiDocumentContent::Element(_) => None,
            })
            .collect()
    }

    pub fn has_element_children(&self) -> bool {
        self.content
            .iter()
            .any(|content| matches!(content, UiDocumentContent::Element(_)))
    }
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
    /// The element's author-facing HTML `id` attribute (empty when it has
    /// none). Distinct from `id`, which is the immutable `data-acacia-id`
    /// join key; the outline exposes this so the shell can seed the inline
    /// id-rename field.
    pub html_id: String,
    pub has_children: bool,
}

mod authoring_ids;
pub mod html_spans;
mod serialize;
mod style;
mod templates;

pub use authoring_ids::add_missing_authoring_ids;
pub use serialize::render_ui_element;
pub use style::{
    css_selector_for_element, edit_stylesheet_field, embedded_style_blocks,
    resolve_element_style_properties, set_inline_style_property, set_stylesheet_property,
    stylesheet_rules, UiEmbeddedStyleBlock, UiResolvedStyleProperty, UiStyleSourceKind,
    UiStylesheetDeclaration, UiStylesheetRule, UiStylesheetSource,
};
pub use templates::{
    insert_ui_element_template, insert_ui_element_template_with_registry,
    UiElementTemplateDescriptor, UiElementTemplateRegistry,
};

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
    #[error("UI element template/tag name '{0}' is invalid")]
    InvalidTemplateName(String),
    #[error("UI element template descriptor '{0}' is already registered")]
    TemplateConflict(String),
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
    #[error(transparent)]
    Splice(html_spans::HtmlSpanError),
}

impl From<html_spans::HtmlSpanError> for UiDocumentError {
    fn from(err: html_spans::HtmlSpanError) -> Self {
        match err {
            // Keep the module's own "does not exist" wording for a missing
            // target so every element edit path reports it identically.
            html_spans::HtmlSpanError::MissingElement(id) => Self::MissingElement(id),
            other => Self::Splice(other),
        }
    }
}

pub fn parse_ui_document(markup: &str) -> Result<UiDocumentElement, UiDocumentError> {
    let mut reader = Reader::from_str(markup);
    reader.config_mut().trim_text(false);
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
                    if !decoded.is_empty() {
                        if let Some(UiDocumentContent::Text(existing)) = current.content.last_mut()
                        {
                            existing.push_str(&decoded);
                        } else {
                            current
                                .content
                                .push(UiDocumentContent::Text(decoded.into_owned()));
                        }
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
        for child in body.element_children() {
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

/// Edit one field of a stable element by byte-surgical splice on the original
/// markup. The rest of the file — doctype, comments, formatting, and untouched
/// `<style>` blocks — survives byte-for-byte, and a splice that would produce
/// markup the parser rejects aborts with an error instead of writing corruption.
pub fn edit_ui_element_field(
    markup: &str,
    element_id: &str,
    field: &str,
    value: &str,
) -> Result<String, UiDocumentError> {
    let edited = match field {
        "text" => html_spans::set_text(markup, element_id, value)?,
        "class" => set_or_clear_attribute(markup, element_id, "class", value)?,
        "style" => set_or_clear_attribute(markup, element_id, "style", value)?,
        attr if attr.starts_with("attr:") => {
            let name = &attr["attr:".len()..];
            if !is_editable_attr_name(name) {
                return Err(UiDocumentError::UnsupportedField(field.to_string()));
            }
            set_or_clear_attribute(markup, element_id, name, value)?
        }
        _ => return Err(UiDocumentError::UnsupportedField(field.to_string())),
    };
    Ok(edited)
}

/// Move an element before/after/into a target element by byte-surgical splice.
/// Moving an element into itself or its own subtree is rejected.
pub fn move_ui_element(
    markup: &str,
    element_id: &str,
    target_id: &str,
    position: html_spans::InsertPosition,
) -> Result<String, UiDocumentError> {
    Ok(html_spans::move_element(
        markup, element_id, target_id, position,
    )?)
}

/// Delete an element (and its subtree) by byte-surgical splice.
pub fn delete_ui_element(markup: &str, element_id: &str) -> Result<String, UiDocumentError> {
    Ok(html_spans::delete_element(markup, element_id)?)
}

/// Duplicate an element as its immediately following sibling, re-stamping fresh
/// `data-acacia-id`s on the copied subtree. Returns the rewritten markup and the
/// copied root's new id so the caller can select the copy.
pub fn duplicate_ui_element(
    markup: &str,
    element_id: &str,
) -> Result<(String, String), UiDocumentError> {
    Ok(html_spans::duplicate_element(markup, element_id)?)
}

/// Set the element's author-facing HTML `id` attribute, or remove it entirely
/// when `new_html_id` is empty. This is distinct from the immutable
/// `data-acacia-id` identity key, which is never touched.
pub fn rename_ui_element_html_id(
    markup: &str,
    element_id: &str,
    new_html_id: &str,
) -> Result<String, UiDocumentError> {
    Ok(set_or_clear_attribute(
        markup,
        element_id,
        "id",
        new_html_id,
    )?)
}

/// Set an attribute to `value`, or remove it entirely when `value` is empty —
/// preserving the tree-model rule that an empty value clears the attribute.
fn set_or_clear_attribute(
    markup: &str,
    element_id: &str,
    name: &str,
    value: &str,
) -> Result<String, html_spans::HtmlSpanError> {
    if value.is_empty() {
        html_spans::remove_attribute(markup, element_id, name)
    } else {
        html_spans::set_attribute(markup, element_id, name, value)
    }
}

fn element_from_start(start: &BytesStart<'_>) -> Result<UiDocumentElement, UiDocumentError> {
    let tag = String::from_utf8_lossy(start.name().as_ref()).into_owned();
    let mut attrs = Vec::new();
    let mut id = String::new();
    for attr in start.attributes() {
        let attr = attr.map_err(|err| UiDocumentError::Parse(err.to_string()))?;
        let key = String::from_utf8_lossy(attr.key.as_ref()).into_owned();
        let value = attr
            .normalized_value(XmlVersion::Implicit1_0)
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
            content: Vec::new(),
        });
    }
    Ok(UiDocumentElement {
        id,
        tag,
        attrs,
        content: Vec::new(),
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
                .normalized_value(XmlVersion::Implicit1_0)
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
        parent.content.push(UiDocumentContent::Element(element));
        return Ok(());
    }
    if root.is_some() {
        return Err(UiDocumentError::MultipleRoots);
    }
    *root = Some(element);
    Ok(())
}

pub(super) fn validate_ids(root: &UiDocumentElement) -> Result<(), UiDocumentError> {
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
    for child in element.element_children() {
        validate_ids_inner(child, ids)?;
    }
    Ok(())
}

fn push_outline_row(element: &UiDocumentElement, depth: i32, rows: &mut Vec<UiDocumentOutlineRow>) {
    if !is_authored_ui_tag(&element.tag) {
        for child in element.element_children() {
            push_outline_row(child, depth, rows);
        }
        return;
    }
    let classes = attr_value(element, "class").unwrap_or_default();
    let inline_style = attr_value(element, "style").unwrap_or_default();
    let html_id = attr_value(element, "id").unwrap_or_default();
    rows.push(UiDocumentOutlineRow {
        id: element.id.clone(),
        tag: element.tag.clone(),
        label: element_label(element),
        depth,
        text: element.direct_text_content().trim().to_owned(),
        classes,
        inline_style,
        html_id,
        has_children: element.has_element_children(),
    });
    for child in element.element_children() {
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
        .element_children()
        .find(|child| is_body_tag(&child.tag))
}

pub(super) fn is_authored_ui_tag(tag: &str) -> bool {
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

pub(super) fn attr_value(element: &UiDocumentElement, name: &str) -> Option<String> {
    element
        .attrs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.clone())
}

pub(super) fn find_element<'a>(
    element: &'a UiDocumentElement,
    element_id: &str,
) -> Option<&'a UiDocumentElement> {
    if element.id == element_id {
        return Some(element);
    }
    for child in element.element_children() {
        if let Some(found) = find_element(child, element_id) {
            return Some(found);
        }
    }
    None
}

fn is_editable_attr_name(name: &str) -> bool {
    !name.is_empty()
        && name != UI_ELEMENT_ID_ATTR
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b':' | b'.'))
}

#[cfg(test)]
#[path = "tests/ui_document/mod.rs"]
mod tests;
