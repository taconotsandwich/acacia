use std::collections::{BTreeMap, HashSet};
use std::ops::Range;

use super::{
    embedded_style_blocks, find_element, html_spans, parse_ui_document, render_ui_element,
    UiDocumentContent, UiDocumentElement, UiDocumentError, UI_ELEMENT_ID_ATTR,
};

/// Editor-authorable creation defaults for one ordinary HTML element.
///
/// A descriptor adds convenience styling and text, never a new DOM type. If a
/// valid tag has no descriptor, the authoring API still inserts it with stable
/// `id` and `data-acacia-id` attributes so every HTML/custom element remains
/// editable through the generic inspector.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UiElementTemplateDescriptor {
    key: String,
    tag: String,
    id_base: String,
    class_name: String,
    text: String,
    css: String,
}

impl UiElementTemplateDescriptor {
    pub fn new(key: impl Into<String>, tag: impl Into<String>) -> Result<Self, UiDocumentError> {
        let key = key.into();
        let tag = tag.into();
        validate_template_name(&key)?;
        validate_template_name(&tag)?;
        Ok(Self {
            id_base: key.clone(),
            key,
            tag,
            class_name: String::new(),
            text: String::new(),
            css: String::new(),
        })
    }

    pub fn with_id_base(mut self, id_base: impl Into<String>) -> Result<Self, UiDocumentError> {
        let id_base = id_base.into();
        validate_template_name(&id_base)?;
        self.id_base = id_base;
        Ok(self)
    }

    pub fn with_class(mut self, class_name: impl Into<String>) -> Self {
        self.class_name = class_name.into();
        self
    }

    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }

    pub fn with_css(mut self, css: impl Into<String>) -> Self {
        self.css = css.into();
        self
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn tag(&self) -> &str {
        &self.tag
    }

    pub fn id_base(&self) -> &str {
        &self.id_base
    }

    pub fn class_name(&self) -> &str {
        &self.class_name
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn css(&self) -> &str {
        &self.css
    }

    /// Resolve a built-in descriptor or create a generic descriptor whose key
    /// is the literal element tag. This preserves the former convenience API
    /// while removing its fixed-element ceiling.
    pub fn from_key(key: &str) -> Result<Self, UiDocumentError> {
        UiElementTemplateRegistry::with_builtins().resolve_or_generic(key)
    }
}

#[derive(Clone, Debug, Default)]
pub struct UiElementTemplateRegistry {
    descriptors: BTreeMap<String, UiElementTemplateDescriptor>,
}

impl UiElementTemplateRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_builtins() -> Self {
        let mut registry = Self::new();
        for descriptor in builtin_descriptors() {
            registry
                .register(descriptor)
                .expect("built-in UI element descriptors are unique and valid");
        }
        registry
    }

    pub fn register(
        &mut self,
        descriptor: UiElementTemplateDescriptor,
    ) -> Result<(), UiDocumentError> {
        if self.descriptors.contains_key(descriptor.key()) {
            return Err(UiDocumentError::TemplateConflict(
                descriptor.key().to_owned(),
            ));
        }
        self.descriptors
            .insert(descriptor.key().to_owned(), descriptor);
        Ok(())
    }

    pub fn get(&self, key: &str) -> Option<&UiElementTemplateDescriptor> {
        self.descriptors.get(key)
    }

    pub fn descriptors(&self) -> impl ExactSizeIterator<Item = &UiElementTemplateDescriptor> {
        self.descriptors.values()
    }

    pub fn resolve_or_generic(
        &self,
        key: &str,
    ) -> Result<UiElementTemplateDescriptor, UiDocumentError> {
        self.get(key)
            .cloned()
            .map(Ok)
            .unwrap_or_else(|| UiElementTemplateDescriptor::new(key, key))
    }
}

/// The chrome an insertion drops into a document, with the authoring CSS each
/// piece carries.
///
/// Every rule that declares padding or a border also declares `box-sizing:
/// border-box`, so the sizes written here are the sizes the chrome occupies. The
/// engine's `box-sizing` initial is the CSS one, `content-box`, under which a
/// declared `width` names the content alone and padding and border grow the box
/// outside it; a 20px toggle with a 1px border would draw 22px. Saying
/// `border-box` once per rule keeps these numbers literal without asking the
/// cascade to disagree with CSS.
fn builtin_descriptors() -> Vec<UiElementTemplateDescriptor> {
    let descriptor = |key: &str, tag: &str, class_name: &str, text: &str, css: &str| {
        UiElementTemplateDescriptor::new(key, tag)
            .expect("static UI element descriptor names are valid")
            .with_class(class_name)
            .with_text(text)
            .with_css(css)
    };
    vec![
        descriptor(
            "panel",
            "panel",
            "acacia-ui-panel",
            "",
            ".acacia-ui-panel { display: flex; flex-direction: column; gap: 8px; box-sizing: border-box; padding: 12px; background-color: rgba(20, 20, 20, 0.78); border-width: 1px; border-color: rgba(255, 255, 255, 0.18); border-radius: 4px; }\n",
        ),
        descriptor(
            "label",
            "label",
            "acacia-ui-label",
            "Label",
            ".acacia-ui-label { color: #ffffff; font-size: 16px; }\n",
        ),
        descriptor(
            "button",
            "button",
            "acacia-ui-button",
            "Button",
            ".acacia-ui-button { box-sizing: border-box; min-width: 96px; min-height: 32px; padding: 6px 12px; background-color: #2f6fed; color: #ffffff; border-width: 1px; border-color: #7fb0ff; border-radius: 4px; text-align: center; cursor: pointer; }\n",
        ),
        descriptor(
            "image",
            "div",
            "acacia-ui-image",
            "",
            ".acacia-ui-image { width: 96px; height: 96px; background-color: rgba(255, 255, 255, 0.12); background-size: contain; background-position: center; background-repeat: no-repeat; }\n",
        ),
        descriptor(
            "input",
            "input",
            "acacia-ui-input",
            "",
            ".acacia-ui-input { box-sizing: border-box; min-width: 160px; min-height: 28px; padding: 4px 8px; background-color: #ffffff; color: #202020; border-width: 1px; border-color: #7f7f7f; border-radius: 3px; }\n",
        ),
        descriptor(
            "toggle",
            "toggle",
            "acacia-ui-toggle",
            "",
            ".acacia-ui-toggle { box-sizing: border-box; width: 20px; height: 20px; background-color: rgba(255, 255, 255, 0.12); border-width: 1px; border-color: rgba(255, 255, 255, 0.4); border-radius: 3px; }\n",
        ),
        descriptor(
            "slider",
            "slider",
            "acacia-ui-slider",
            "",
            ".acacia-ui-slider { width: 160px; height: 6px; background-color: rgba(255, 255, 255, 0.25); border-radius: 3px; }\n",
        ),
        descriptor(
            "video",
            "video",
            "acacia-ui-video",
            "",
            ".acacia-ui-video { box-sizing: border-box; width: 320px; height: 180px; background-color: #000000; border-width: 1px; border-color: rgba(255, 255, 255, 0.18); }\n",
        ),
    ]
}

fn validate_template_name(name: &str) -> Result<(), UiDocumentError> {
    let mut characters = name.chars();
    let valid_start = characters
        .next()
        .is_some_and(|character| character.is_ascii_alphabetic());
    let valid_rest = characters
        .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | ':'));
    if !valid_start || !valid_rest {
        return Err(UiDocumentError::InvalidTemplateName(name.to_owned()));
    }
    Ok(())
}

pub fn insert_ui_element_template(
    markup: &str,
    parent_element_id: &str,
    template_key: &str,
) -> Result<(String, String), UiDocumentError> {
    insert_ui_element_template_with_registry(
        markup,
        parent_element_id,
        template_key,
        &UiElementTemplateRegistry::with_builtins(),
    )
}

pub fn insert_ui_element_template_with_registry(
    markup: &str,
    parent_element_id: &str,
    template_key: &str,
    registry: &UiElementTemplateRegistry,
) -> Result<(String, String), UiDocumentError> {
    let template = registry.resolve_or_generic(template_key)?;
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
    let with_css = ensure_template_styles(markup, &template)?;

    // 2. Render the new element and place it with an indentation-aware splice.
    //    Rendering a new element is the serializer's only remaining job.
    let fragment = render_ui_element(&template_element(&template, &new_id));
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
    for child in element.element_children() {
        collect_element_ids(child, ids);
    }
}

fn template_element(template: &UiElementTemplateDescriptor, id: &str) -> UiDocumentElement {
    let mut attrs = vec![
        (UI_ELEMENT_ID_ATTR.to_string(), id.to_string()),
        ("id".to_string(), id.to_string()),
    ];
    if !template.class_name().is_empty() {
        attrs.push(("class".to_string(), template.class_name().to_string()));
    }
    let content = if template.text().is_empty() {
        Vec::new()
    } else {
        vec![UiDocumentContent::Text(template.text().to_string())]
    };
    UiDocumentElement {
        id: id.to_string(),
        tag: template.tag().to_string(),
        attrs,
        content,
    }
}

/// Add the template's authoring CSS rule to the document's embedded `<style>`
/// block by a surgical splice. The rule is idempotent — if any embedded block
/// already carries the template class, the markup is returned unchanged — and a
/// document without a `<style>` block gets one created next to its `<head>`.
fn ensure_template_styles(
    markup: &str,
    template: &UiElementTemplateDescriptor,
) -> Result<String, UiDocumentError> {
    let rule = template.css().trim();
    if rule.is_empty() {
        return Ok(markup.to_string());
    }
    let class = template.class_name();
    let blocks = embedded_style_blocks(markup);
    if !class.is_empty() && blocks.iter().any(|block| block.css.contains(class)) {
        return Ok(markup.to_string());
    }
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
