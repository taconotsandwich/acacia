use std::collections::HashSet;

use super::{
    document_body_mut, find_element_mut, parse_ui_document, serialize_ui_document, validate_ids,
    UiDocumentElement, UiDocumentError, UI_ELEMENT_ID_ATTR,
};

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
