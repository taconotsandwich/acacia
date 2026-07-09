use std::collections::HashSet;
use std::ops::Range;

use super::{
    embedded_style_blocks, find_element, html_spans, parse_ui_document, render_ui_element,
    UiDocumentElement, UiDocumentError, UI_ELEMENT_ID_ATTR,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UiElementTemplate {
    Panel,
    Label,
    Button,
    Image,
    Input,
    Toggle,
    Slider,
    Video,
}

impl UiElementTemplate {
    pub fn from_key(key: &str) -> Result<Self, UiDocumentError> {
        match key {
            "panel" => Ok(Self::Panel),
            "label" => Ok(Self::Label),
            "button" => Ok(Self::Button),
            "image" => Ok(Self::Image),
            "input" => Ok(Self::Input),
            "toggle" => Ok(Self::Toggle),
            "slider" => Ok(Self::Slider),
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
            Self::Input => "input",
            Self::Toggle => "toggle",
            Self::Slider => "slider",
            Self::Video => "video",
        }
    }

    fn tag(self) -> &'static str {
        match self {
            Self::Panel => "panel",
            Self::Label => "label",
            Self::Button => "button",
            Self::Image => "div",
            // Control tags recognized by the runtime's element vocabulary
            // (`dotnet/.../UiDocument.cs` maps `input`/`toggle`/`slider` to the
            // TextField/Toggle/Slider controls); each parses and lays out as a
            // styled box today, with native interaction arriving in Phase 3.
            Self::Input => "input",
            Self::Toggle => "toggle",
            Self::Slider => "slider",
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
            Self::Input => "acacia-ui-input",
            Self::Toggle => "acacia-ui-toggle",
            Self::Slider => "acacia-ui-slider",
            Self::Video => "acacia-ui-video",
        }
    }

    fn text(self) -> &'static str {
        match self {
            Self::Panel => "",
            Self::Label => "Label",
            Self::Button => "Button",
            Self::Image => "",
            Self::Input => "",
            Self::Toggle => "",
            Self::Slider => "",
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
            // A text-entry-styled box; native text editing lands in Phase 3.
            Self::Input => {
                ".acacia-ui-input { min-width: 160px; min-height: 28px; padding: 4px 8px; background-color: #ffffff; color: #202020; border-width: 1px; border-color: #7f7f7f; border-radius: 3px; }\n"
            }
            // A compact checkbox-styled box; native toggling lands in Phase 3.
            Self::Toggle => {
                ".acacia-ui-toggle { width: 20px; height: 20px; background-color: rgba(255, 255, 255, 0.12); border-width: 1px; border-color: rgba(255, 255, 255, 0.4); border-radius: 3px; }\n"
            }
            // A horizontal track box; native dragging lands in Phase 3.
            Self::Slider => {
                ".acacia-ui-slider { width: 160px; height: 6px; background-color: rgba(255, 255, 255, 0.25); border-radius: 3px; }\n"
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
    let root = parse_ui_document(markup)?;
    let new_id = next_template_element_id(&root, template.id_base());

    let parent_element_id = parent_element_id.trim();
    if !parent_element_id.is_empty() && find_element(&root, parent_element_id).is_none() {
        return Err(UiDocumentError::MissingElement(
            parent_element_id.to_string(),
        ));
    }

    // 1. Add the template's authoring CSS to the embedded `<style>` block by a
    //    surgical splice, never a whole-file regenerate.
    let with_css = ensure_template_styles(markup, template)?;

    // 2. Render the new element and place it with an indentation-aware splice.
    //    Rendering a new element is the serializer's only remaining job.
    let fragment = render_ui_element(&template_element(template, &new_id));
    let inserted = if parent_element_id.is_empty() {
        html_spans::insert_into_body(&with_css, &fragment)?
    } else {
        html_spans::insert_element(
            &with_css,
            parent_element_id,
            html_spans::InsertPosition::Into,
            &fragment,
        )?
    };

    Ok((inserted, new_id))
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

/// Add the template's authoring CSS rule to the document's embedded `<style>`
/// block by a surgical splice. The rule is idempotent — if any embedded block
/// already carries the template class, the markup is returned unchanged — and a
/// document without a `<style>` block gets one created next to its `<head>`.
fn ensure_template_styles(
    markup: &str,
    template: UiElementTemplate,
) -> Result<String, UiDocumentError> {
    let class = template.class_name();
    let blocks = embedded_style_blocks(markup);
    if blocks.iter().any(|block| block.css.contains(class)) {
        return Ok(markup.to_string());
    }
    let rule = template.css().trim();
    match blocks.first() {
        Some(block) => {
            let content = append_rule_to_style_content(&block.css, rule);
            Ok(splice(markup, block.content_range.clone(), &content))
        }
        None => insert_style_block(markup, rule),
    }
}

/// Append a CSS rule to the raw text inside a `<style>` block, keeping the
/// existing content byte-identical and matching the indentation of the closing
/// `</style>` line one level deeper.
fn append_rule_to_style_content(content: &str, rule: &str) -> String {
    match content.rfind('\n') {
        Some(newline)
            if content[newline + 1..]
                .bytes()
                .all(|b| b == b' ' || b == b'\t') =>
        {
            let close_indent = &content[newline + 1..];
            format!(
                "{}{close_indent}  {rule}\n{close_indent}",
                &content[..=newline]
            )
        }
        _ => {
            let separator = if content.is_empty() || content.ends_with('\n') {
                ""
            } else {
                "\n"
            };
            format!("{content}{separator}{rule}\n")
        }
    }
}

/// Create a `<style>` block for a document that has none, placing it just inside
/// the existing `<head>`, or synthesizing a `<head>` before `<body>` when the
/// document has no head. `parse_ui_document` has already guaranteed a `<body>`.
fn insert_style_block(markup: &str, rule: &str) -> Result<String, UiDocumentError> {
    let lower = markup.to_ascii_lowercase();
    if let Some(head_close) = lower.find("</head>") {
        return Ok(splice(
            markup,
            head_close..head_close,
            &format!("<style>\n{rule}\n</style>\n"),
        ));
    }
    if let Some(body_open) = lower.find("<body") {
        return Ok(splice(
            markup,
            body_open..body_open,
            &format!("<head>\n<style>\n{rule}\n</style>\n</head>\n"),
        ));
    }
    Err(UiDocumentError::MissingBody)
}

fn splice(original: &str, range: Range<usize>, replacement: &str) -> String {
    let mut result = String::with_capacity(original.len() + replacement.len());
    result.push_str(&original[..range.start]);
    result.push_str(replacement);
    result.push_str(&original[range.end..]);
    result
}
