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
    pub has_children: bool,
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
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UiElementTemplate {
    Panel,
    Label,
    Button,
}

impl UiElementTemplate {
    pub fn from_key(key: &str) -> Result<Self, UiDocumentError> {
        match key {
            "panel" => Ok(Self::Panel),
            "label" => Ok(Self::Label),
            "button" => Ok(Self::Button),
            other => Err(UiDocumentError::UnsupportedTemplate(other.to_string())),
        }
    }

    fn id_base(self) -> &'static str {
        match self {
            Self::Panel => "panel",
            Self::Label => "label",
            Self::Button => "button",
        }
    }

    fn tag(self) -> &'static str {
        match self {
            Self::Panel => "panel",
            Self::Label => "label",
            Self::Button => "button",
        }
    }

    fn class_name(self) -> &'static str {
        match self {
            Self::Panel => "acacia-ui-panel",
            Self::Label => "acacia-ui-label",
            Self::Button => "acacia-ui-button",
        }
    }

    fn text(self) -> &'static str {
        match self {
            Self::Panel => "",
            Self::Label => "Label",
            Self::Button => "Button",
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
    if element.id.is_empty() && is_authored_ui_element(element) {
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
    if !is_authored_ui_element(element) {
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

fn is_authored_ui_element(element: &UiDocumentElement) -> bool {
    !matches!(
        element.tag.to_ascii_lowercase().as_str(),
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

#[cfg(test)]
mod tests {
    use super::{
        edit_ui_element_field, insert_ui_element_template, outline_rows, parse_ui_document,
        serialize_ui_document,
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
