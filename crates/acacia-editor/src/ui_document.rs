use std::collections::HashSet;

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
    insert_ui_element_template, insert_ui_element_template_with_registry, UiElementTemplate,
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
    let html_id = attr_value(element, "id").unwrap_or_default();
    rows.push(UiDocumentOutlineRow {
        id: element.id.clone(),
        tag: element.tag.clone(),
        label: element_label(element),
        depth,
        text: element.text.clone(),
        classes,
        inline_style,
        html_id,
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
    for child in &element.children {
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
mod tests {
    use super::{
        add_missing_authoring_ids, css_selector_for_element, edit_stylesheet_field,
        edit_ui_element_field, embedded_style_blocks, insert_ui_element_template,
        insert_ui_element_template_with_registry, linked_stylesheet_hrefs, outline_rows,
        parse_ui_document, render_ui_element, resolve_element_style_properties,
        set_stylesheet_property, stylesheet_rules, UiElementTemplateDescriptor,
        UiElementTemplateRegistry, UiStyleSourceKind, UiStylesheetSource,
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

    /// A hand-authored document carrying the fidelity-sensitive constructs a
    /// regenerating serializer would destroy: a doctype, a leading comment, and
    /// an inline `<style>` block with its own comment.
    const RICH: &str = "<!doctype html>\n<!-- hand authored hud -->\n<html>\n  <head>\n    <style>\n      #panel { width: 240px; }\n      /* keep me verbatim */\n    </style>\n  </head>\n  <body>\n    <panel data-acacia-id=\"panel\" id=\"panel\" class=\"root\">\n      <label data-acacia-id=\"title\">Title</label>\n      <button data-acacia-id=\"start\" class=\"primary\">Start</button>\n    </panel>\n  </body>\n</html>\n";

    #[test]
    fn element_field_edit_touches_only_the_target_span() {
        let edited = edit_ui_element_field(RICH, "start", "text", "Play").unwrap();
        // Doctype, comment, and the inline style block (with its comment) survive.
        assert!(edited.starts_with("<!doctype html>\n<!-- hand authored hud -->\n"));
        assert!(edited.contains("#panel { width: 240px; }"));
        assert!(edited.contains("/* keep me verbatim */"));
        // The only change is the button text; reversing it recovers the original.
        assert!(edited.contains(">Play</button>"));
        assert_eq!(edited.replace(">Play<", ">Start<"), RICH);
    }

    #[test]
    fn attribute_edit_leaves_the_rest_byte_identical() {
        let edited = edit_ui_element_field(RICH, "start", "class", "primary wide").unwrap();
        assert_eq!(edited.replace("\"primary wide\"", "\"primary\""), RICH);
    }

    #[test]
    fn template_insert_preserves_prolog_comment_and_existing_style() {
        let (edited, inserted_id) = insert_ui_element_template(RICH, "panel", "button").unwrap();

        assert_eq!(inserted_id, "button");
        // Fidelity-sensitive constructs are untouched.
        assert!(edited.starts_with("<!doctype html>\n<!-- hand authored hud -->\n"));
        assert!(edited.contains("      #panel { width: 240px; }\n"));
        assert!(edited.contains("/* keep me verbatim */"));
        // The existing element bytes are preserved verbatim.
        assert!(
            edited.contains("<button data-acacia-id=\"start\" class=\"primary\">Start</button>")
        );
        // The new element and its authoring CSS are added.
        assert!(edited.contains("data-acacia-id=\"button\""));
        assert!(edited.contains(".acacia-ui-button"));
        parse_ui_document(&edited).unwrap();
    }

    #[test]
    fn splice_failure_reports_missing_element() {
        let err = edit_ui_element_field(RICH, "ghost", "text", "x").unwrap_err();
        assert!(matches!(err, super::UiDocumentError::MissingElement(id) if id == "ghost"));
    }

    #[test]
    fn serializes_empty_elements_with_explicit_end_tags() {
        let root =
            parse_ui_document(r#"<html><body><label data-acacia-id="label"/></body></html>"#)
                .unwrap();
        assert!(render_ui_element(&root).contains("<label data-acacia-id=\"label\"></label>"));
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
    fn inserts_control_templates_with_runtime_tags_and_css() {
        // The three controls added for the full insertion vocabulary use the
        // element tags the runtime recognizes (`input`/`toggle`/`slider`), a
        // stable authoring id, and their own authoring CSS rule.
        for (key, tag, class) in [
            ("input", "input", "acacia-ui-input"),
            ("toggle", "toggle", "acacia-ui-toggle"),
            ("slider", "slider", "acacia-ui-slider"),
        ] {
            let (edited, inserted_id) = insert_ui_element_template(MARKUP, "panel", key).unwrap();

            assert_eq!(inserted_id, key);
            assert!(edited.contains(&format!("data-acacia-id=\"{key}\"")));
            assert!(edited.contains(&format!("<{tag}")));
            assert!(edited.contains(&format!("class=\"{class}\"")));
            assert!(edited.contains(&format!(".{class}")));

            // The document round-trips and the control shows up in the outline
            // under its parent.
            let rows = outline_rows(&parse_ui_document(&edited).unwrap());
            let inserted = rows
                .iter()
                .find(|row| row.id == key)
                .expect("inserted control row");
            assert_eq!(inserted.depth, 1);
        }
    }

    #[test]
    fn inserts_every_valid_html_or_custom_element_as_a_generic_template() {
        for tag in ["section", "article", "nav", "details", "custom-widget"] {
            let (edited, inserted_id) = insert_ui_element_template(MARKUP, "panel", tag).unwrap();
            assert_eq!(inserted_id, tag);
            assert!(edited.contains(&format!("<{tag} data-acacia-id=\"{tag}\" id=\"{tag}\"")));
            let rows = outline_rows(&parse_ui_document(&edited).unwrap());
            let inserted = rows
                .iter()
                .find(|row| row.id == tag)
                .expect("generic element appears in the authoring outline");
            assert_eq!(inserted.tag, tag);
            assert!(inserted.classes.is_empty());
        }
    }

    #[test]
    fn package_descriptor_registry_supplies_defaults_without_new_dom_types() {
        let mut registry = UiElementTemplateRegistry::with_builtins();
        registry
            .register(
                UiElementTemplateDescriptor::new("shader-preview", "figure")
                    .unwrap()
                    .with_class("shader-preview")
                    .with_text("Preview")
                    .with_css(".shader-preview { width: 180px; height: 96px; }"),
            )
            .unwrap();
        let (edited, inserted_id) =
            insert_ui_element_template_with_registry(MARKUP, "panel", "shader-preview", &registry)
                .unwrap();

        assert_eq!(inserted_id, "shader-preview");
        assert!(edited.contains("<figure data-acacia-id=\"shader-preview\""));
        assert!(edited.contains("class=\"shader-preview\""));
        assert!(edited.contains(">Preview</figure>"));
        assert!(edited.contains(".shader-preview { width: 180px; height: 96px; }"));
    }

    #[test]
    fn rejects_invalid_generic_tag_names_and_descriptor_conflicts() {
        let error = insert_ui_element_template(MARKUP, "panel", "bad tag")
            .unwrap_err()
            .to_string();
        assert!(error.contains("name 'bad tag' is invalid"));

        let mut registry = UiElementTemplateRegistry::with_builtins();
        let error = registry
            .register(UiElementTemplateDescriptor::new("button", "button").unwrap())
            .unwrap_err()
            .to_string();
        assert!(error.contains("already registered"));
    }
}
