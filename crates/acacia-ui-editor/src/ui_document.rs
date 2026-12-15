//! Authoring a UI document: reading what the author wrote, and rewriting it in
//! place.
//!
//! The editor does not model a UI document. It reads the compiler's source
//! tree to show one, and it edits the file with source-preserving splices —
//! doctype, comments, formatting, quote styles and untouched `<style>` blocks
//! all survive byte-for-byte. Every rewrite is accepted only if the document
//! still compiles against the assembled authoring manifest, so an edit can
//! never leave a document the project cannot import.

pub use acacia_ui_compiler::{LOCAL_ID_ATTRIBUTE, UISourceDocument};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UIDocumentOutlineRow {
    pub id: String,
    pub tag: String,
    pub label: String,
    pub depth: i32,
    pub text: String,
    pub classes: String,
    pub inline_style: String,
    /// The element's author-facing HTML `id` attribute (empty when it has
    /// none). Distinct from `id`, which is the immutable `acacia-id`
    /// join key; the outline exposes this so the shell can seed the inline
    /// id-rename field.
    pub html_id: String,
    pub has_children: bool,
}

mod authoring;
mod authoring_ids;
mod controls;
pub mod html_spans;
mod outline;
mod rewrite;
mod style;
mod templates;

#[cfg(feature = "shell")]
pub(crate) use authoring::compile;
pub use authoring::{authoring_manifest, check, describe, ui_source};
pub use authoring_ids::add_missing_authoring_ids;
pub use controls::{
    UIAuthoringControl, UIControlSubject, UIElementControl, UIPackageElementControl, UISlotControl,
    ui_element_controls, ui_element_slots, ui_package_element_controls, ui_style_property_control,
};
pub use outline::outline_rows;
#[cfg(feature = "host")]
pub(crate) use style::in_cascade_order;
pub use style::{
    UIEmbeddedStyleBlock, UIResolvedStyleProperty, UIStyleAnimation, UIStyleCondition, UIStyleConditionKind,
    UIStyleFacts, UIStyleSourceKind, UIStylesheetDeclaration, UIStylesheetRule, UIStylesheetSource,
    css_selector_for_element, edit_stylesheet_field, embedded_style_blocks, insert_embedded_style_block,
    resolve_element_style_properties, set_inline_style_property, set_stylesheet_property, stylesheet_rules,
    ui_style_facts,
};
pub use templates::{
    UIElementTemplateDescriptor, UIElementTemplateRegistry, insert_ui_element_template,
    insert_ui_element_template_with_registry,
};

#[derive(Debug, thiserror::Error)]
pub enum UIDocumentError {
    #[error("{0}")]
    Compile(acacia_ui_compiler::UICompileErrors),
    #[error("the authoring manifest does not assemble: {0}")]
    Manifest(#[from] acacia_ui_api::UIAuthoringMergeError),
    #[error("UI HTML document must contain a body element")]
    MissingBody,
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

impl From<html_spans::HtmlSpanError> for UIDocumentError {
    fn from(err: html_spans::HtmlSpanError) -> Self {
        match err {
            // Keep the module's own "does not exist" wording for a missing
            // target so every element edit path reports it identically.
            html_spans::HtmlSpanError::MissingElement(id) => Self::MissingElement(id),
            other => Self::Splice(other),
        }
    }
}

/// The element children of `index`, in source order.
pub(crate) fn element_children(source: &UISourceDocument, index: u32) -> impl Iterator<Item = u32> + '_ {
    source
        .node(index)
        .map(|node| node.children.clone())
        .unwrap_or_default()
        .into_iter()
        .filter(move |child| source.node(*child).is_some_and(|node| node.element().is_some()))
}

/// The element's authoring identity, when it has one.
pub(crate) fn local_id(source: &UISourceDocument, index: u32) -> Option<&str> {
    source
        .attribute(index, LOCAL_ID_ATTRIBUTE)
        .filter(|value| !value.is_empty())
}

/// The element `element_id` names, searched from the document element.
pub(crate) fn element_with_local_id(source: &UISourceDocument, element_id: &str) -> Option<u32> {
    (0..source.nodes().len() as u32).find(|index| local_id(source, *index) == Some(element_id))
}

/// Edit one field of a stable element by byte-surgical splice on the original
/// markup. The rest of the file — doctype, comments, formatting, and untouched
/// `<style>` blocks — survives byte-for-byte, and a splice that would produce a
/// document the importer rejects aborts with an error instead of writing
/// corruption.
pub fn edit_ui_element_field(
    path: Option<&Path>,
    markup: &str,
    element_id: &str,
    field: &str,
    value: &str,
) -> Result<String, UIDocumentError> {
    let edited = match field {
        "text" => html_spans::set_text(path, markup, element_id, value)?,
        "class" => set_or_clear_attribute(path, markup, element_id, "class", value)?,
        "style" => set_or_clear_attribute(path, markup, element_id, "style", value)?,
        attr if attr.starts_with("attr:") => {
            let name = &attr["attr:".len()..];
            if !is_editable_attr_name(name) {
                return Err(UIDocumentError::UnsupportedField(field.to_string()));
            }
            set_or_clear_attribute(path, markup, element_id, name, value)?
        }
        _ => return Err(UIDocumentError::UnsupportedField(field.to_string())),
    };
    Ok(edited)
}

/// Move an element before/after/into a target element by byte-surgical splice.
/// Moving an element into itself or its own subtree is rejected.
pub fn move_ui_element(
    path: Option<&Path>,
    markup: &str,
    element_id: &str,
    target_id: &str,
    position: html_spans::InsertPosition,
) -> Result<String, UIDocumentError> {
    Ok(html_spans::move_element(path, markup, element_id, target_id, position)?)
}

/// Delete an element (and its subtree) by byte-surgical splice.
pub fn delete_ui_element(path: Option<&Path>, markup: &str, element_id: &str) -> Result<String, UIDocumentError> {
    Ok(html_spans::delete_element(path, markup, element_id)?)
}

/// Duplicate an element as its immediately following sibling, re-stamping fresh
/// `acacia-id`s on the copied subtree. Returns the rewritten markup and the
/// copied root's new id so the caller can select the copy.
pub fn duplicate_ui_element(
    path: Option<&Path>,
    markup: &str,
    element_id: &str,
) -> Result<(String, String), UIDocumentError> {
    Ok(html_spans::duplicate_element(path, markup, element_id)?)
}

/// Set the element's author-facing HTML `id` attribute, or remove it entirely
/// when `new_html_id` is empty. This is distinct from the immutable
/// `acacia-id` identity key, which is never touched.
pub fn rename_ui_element_html_id(
    path: Option<&Path>,
    markup: &str,
    element_id: &str,
    new_html_id: &str,
) -> Result<String, UIDocumentError> {
    Ok(set_or_clear_attribute(path, markup, element_id, "id", new_html_id)?)
}

/// Set an attribute to `value`, or remove it entirely when `value` is empty —
/// preserving the tree-model rule that an empty value clears the attribute.
fn set_or_clear_attribute(
    path: Option<&Path>,
    markup: &str,
    element_id: &str,
    name: &str,
    value: &str,
) -> Result<String, html_spans::HtmlSpanError> {
    if value.is_empty() {
        html_spans::remove_attribute(path, markup, element_id, name)
    } else {
        html_spans::set_attribute(path, markup, element_id, name, value)
    }
}

fn is_editable_attr_name(name: &str) -> bool {
    !name.is_empty()
        && name != LOCAL_ID_ATTRIBUTE
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b':' | b'.'))
}

#[cfg(test)]
#[path = "tests/ui_document/mod.rs"]
mod tests;
