//! UI documents stored inside `acacia_node::NodeAsset` (`NodeFile`).
//!
//! Each compiled HTML document is a standard `NodeFile` whose general nodes
//! represent the element and text hierarchy (plus `<template>` subtrees). The
//! document root carries `acacia.ui.Document` with inline stylesheet blocks,
//! external stylesheet links, binding slots, package requirements, tables, and
//! `<acacia-component>` node-instance provenance. Every element carries
//! `acacia.ui.Element` and every text node carries `acacia.ui.Text`.

pub mod binding;
mod codec;
pub mod collection;
pub mod error;
pub mod text;
mod validate;

use acacia_node::{NodeAsset, NodeFile};
use acacia_ui_api::{UIAuthoringDigest, UIAuthoringEntryId, UIBindingId};
use acacia_ui_style::{Declaration, LayerDeclaration, LayerSegment, StyleRule, Stylesheet, parse_inline_style};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use binding::{
    UIBindingKind, UIBindingSlotDef, UIBindingSurface, UIBindingTarget, UIElementBinding, binding_attribute,
    binding_attributes, binding_inverts, binding_selection_mode, bound_property,
};
pub use collection::{
    INDEX_REFERENCE, ITEM_REFERENCE, KEY_REFERENCE, UICollectionFieldDef, UICollectionViewDef, UIItemBindingDef,
    UIItemSource, UIItemTemplateDef, UIListLayout, UITableColumnDef, UITableDef,
};
pub use error::UINodeDocumentError;
pub use text::{UITextSlotDef, writable_text_slot};

/// Component key on the document root `NodeData` carrying document-wide UI data.
pub const UI_DOCUMENT_COMPONENT: &str = "acacia.ui.Document";
/// Component key on every UI element `NodeData`.
pub const UI_ELEMENT_COMPONENT: &str = "acacia.ui.Element";
/// Component key on every UI text `NodeData`.
pub const UI_TEXT_COMPONENT: &str = "acacia.ui.Text";
/// Component key on every `<template>` root `NodeData`.
pub const UI_TEMPLATE_COMPONENT: &str = "acacia.ui.Template";

/// Deterministic UUIDv5 namespace for UI document nodes and component sources.
pub const UI_NODE_NAMESPACE: Uuid = Uuid::from_bytes([
    0x7c, 0x91, 0x4e, 0x2a, 0x3b, 0x5d, 0x4f, 0x82, 0xa1, 0x06, 0xe4, 0x53, 0x98, 0x11, 0xd0, 0x7a,
]);

/// Whether `file` is a UI node document (carries [`UI_DOCUMENT_COMPONENT`]).
pub fn is_ui_node_file(file: &NodeFile) -> bool {
    file.nodes
        .iter()
        .any(|node| node.components.contains_key(UI_DOCUMENT_COMPONENT))
}

/// Format parsed CSS declarations into a CSS inline-style string.
pub fn format_inline_style(declarations: &[Declaration]) -> String {
    let mut out = String::new();
    for (index, declaration) in declarations.iter().enumerate() {
        if index > 0 {
            out.push_str("; ");
        }
        out.push_str(declaration.value.written_as());
        out.push_str(": ");
        out.push_str(declaration.value.css());
        if declaration.important {
            out.push_str(" !important");
        }
    }
    out
}

/// Authored file and line provenance for a node or component use site.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UISourceLocation {
    pub document: String,
    pub line: u32,
}

/// Node-instance provenance stored on nodes expanded from `<acacia-component>`.
///
/// At mount time, `is_root` nodes receive `acacia_node::NodeInstance` and all
/// nodes carrying this reference receive `acacia_node::NodeInstanceSource`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UINodeInstanceRef {
    /// Expanded instance root UUID (`NodeData.id` of the first root of this expansion).
    pub instance_root: Uuid,
    /// Canonical component source path (`"<doc>#<component>"`).
    pub source_path: String,
    /// Deterministic UUID of the authored source node inside the component definition.
    pub source_node: Uuid,
    /// Whether this node is the root node of the component expansion.
    pub is_root: bool,
}

/// One `<acacia-component>` expansion recorded on the document root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UIComponentInstanceMeta {
    /// Instance root UUID shared by [`UINodeInstanceRef::instance_root`].
    pub id: Uuid,
    /// Custom element tag name of the expanded component.
    pub component: String,
    /// Canonical component source path (`"<doc>#<component>"`).
    pub source_path: String,
    /// Enclosing instance root UUID for nested expansions.
    pub parent: Option<Uuid>,
    /// Authored file and line of the custom element use site.
    pub source: UISourceLocation,
}

/// One entry in the document's tree-ordered cascade.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UIStyleEntry {
    /// An inline `<style>` block (validated and URL-rebased at compile time).
    Inline(String),
    /// A `<link rel="stylesheet" href="...">` reference (rebased onto the entry document).
    Link(String),
}

/// One engine package requirement recorded on the document root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UIPackageRequirement {
    pub owner: String,
    pub schema_version: u32,
    pub runtime_extension: Option<String>,
}

/// One element owned by an optional engine package.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UIPackageElement {
    pub element: Uuid,
    pub entry: UIAuthoringEntryId,
    pub package: u32,
}

/// One authored UI element node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UIElementNode {
    pub tag: String,
    pub dom_id: Option<String>,
    pub classes: Vec<String>,
    pub local_id: Option<String>,
    pub attributes: Vec<(String, String)>,
    pub inline_style_css: Option<String>,
    pub is_select_picker: bool,
    pub children: Vec<Uuid>,
}

impl UIElementNode {
    /// Parse the element's validated inline CSS declarations.
    pub fn inline_declarations(&self) -> Vec<Declaration> {
        self.inline_style_css
            .as_deref()
            .filter(|css| !css.trim().is_empty())
            .map(parse_inline_style)
            .unwrap_or_default()
    }

    /// Look up an authored attribute by exact name.
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(attr, _)| attr == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Element or text payload of one [`UINode`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UINodeKind {
    Element(UIElementNode),
    Text(String),
}

/// One node (element or text) inside a [`UINodeDocument`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UINode {
    pub id: Uuid,
    pub parent: Option<Uuid>,
    pub instance: Option<UINodeInstanceRef>,
    pub source: UISourceLocation,
    pub kind: UINodeKind,
}

/// Validated UI document decoded from (or encoded into) a `NodeAsset`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UINodeDocument {
    pub root: Uuid,
    pub nodes: Vec<UINode>,
    pub instances: Vec<UIComponentInstanceMeta>,
    pub styles: Vec<UIStyleEntry>,
    pub binding_slots: Vec<UIBindingSlotDef>,
    pub bindings: Vec<UIElementBinding>,
    pub item_templates: Vec<UIItemTemplateDef>,
    pub item_bindings: Vec<UIItemBindingDef>,
    pub collection_views: Vec<UICollectionViewDef>,
    pub tables: Vec<UITableDef>,
    pub collection_fields: Vec<UICollectionFieldDef>,
    pub packages: Vec<UIPackageRequirement>,
    pub package_elements: Vec<UIPackageElement>,
    pub manifest_digest: UIAuthoringDigest,
    pub source_document: String,
}

impl UINodeDocument {
    /// Validate this document in place.
    pub fn validate(&self) -> Result<(), UINodeDocumentError> {
        validate::validate(self)
    }

    /// Encode this validated document into a standard general-node [`NodeFile`].
    pub fn to_node_file(&self) -> Result<NodeFile, UINodeDocumentError> {
        self.validate()?;
        codec::encode_node_file(self)
    }

    /// Encode this validated document into a [`NodeAsset`].
    pub fn to_node_asset(&self) -> Result<NodeAsset, UINodeDocumentError> {
        self.to_node_file().map(NodeAsset)
    }

    /// Encode this document into packed binary `NodeAsset` bytes.
    #[cfg(any(feature = "authoring", test))]
    pub fn to_node_bytes(&self) -> Result<Vec<u8>, UINodeDocumentError> {
        let file = self.to_node_file()?;
        acacia_node::binary::write::write_binary(&file).map_err(|error| UINodeDocumentError::NodeBinaryEncode {
            detail: error.to_string(),
        })
    }

    /// Decode and validate a UI document from a [`NodeFile`].
    pub fn from_node_file(file: &NodeFile) -> Result<Self, UINodeDocumentError> {
        let doc = codec::decode_node_file(file)?;
        doc.validate()?;
        Ok(doc)
    }

    /// Decode and validate a UI document from a [`NodeAsset`].
    pub fn from_node_asset(asset: &NodeAsset) -> Result<Self, UINodeDocumentError> {
        Self::from_node_file(&asset.0)
    }

    /// Decode packed binary `NodeAsset` bytes into both the [`NodeAsset`] and
    /// validated [`UINodeDocument`].
    pub fn from_node_bytes(bytes: &[u8]) -> Result<(NodeAsset, Self), UINodeDocumentError> {
        let file =
            acacia_node::binary::read::read_binary(bytes).map_err(|error| UINodeDocumentError::NodeBinaryDecode {
                detail: error.to_string(),
            })?;
        let doc = Self::from_node_file(&file)?;
        Ok((NodeAsset(file), doc))
    }

    /// Find a node by its UUID.
    pub fn node(&self, id: Uuid) -> Option<&UINode> {
        self.nodes.iter().find(|node| node.id == id)
    }

    /// Find an element node by its UUID.
    pub fn element(&self, id: Uuid) -> Option<&UIElementNode> {
        match &self.node(id)?.kind {
            UINodeKind::Element(element) => Some(element),
            UINodeKind::Text(_) => None,
        }
    }

    /// Find a text node's content by its UUID.
    pub fn text(&self, id: Uuid) -> Option<&str> {
        match &self.node(id)?.kind {
            UINodeKind::Text(text) => Some(text.as_str()),
            UINodeKind::Element(_) => None,
        }
    }

    /// Find a component expansion metadata entry by its instance root UUID.
    pub fn instance(&self, id: Uuid) -> Option<&UIComponentInstanceMeta> {
        self.instances.iter().find(|instance| instance.id == id)
    }

    /// Instance chain of `node`, outermost component instance first.
    pub fn instance_path(&self, node: Uuid) -> Vec<Uuid> {
        let mut path = Vec::new();
        let mut next = self
            .node(node)
            .and_then(|node| node.instance.as_ref())
            .map(|i| i.instance_root);
        while let Some(id) = next {
            path.push(id);
            next = self.instance(id).and_then(|instance| instance.parent);
        }
        path.reverse();
        path
    }

    /// Authored line number of `node`.
    pub fn source_line(&self, node: Uuid) -> Option<u32> {
        self.node(node).map(|entry| entry.source.line)
    }

    /// Authored file and line of `node`.
    pub fn source_location(&self, node: Uuid) -> Option<&UISourceLocation> {
        self.node(node).map(|entry| &entry.source)
    }

    /// Linked stylesheet hrefs in exact tree order.
    pub fn stylesheet_links(&self) -> Vec<&str> {
        self.styles
            .iter()
            .filter_map(|entry| match entry {
                UIStyleEntry::Link(href) => Some(href.as_str()),
                UIStyleEntry::Inline(_) => None,
            })
            .collect()
    }

    /// Parse all inline `<style>` entries in tree order, splitting into runs
    /// around each linked stylesheet placeholder (empty sheet at `2 * link + 1`)
    /// while remapping anonymous `@layer` identifiers across blocks.
    pub fn parse_inline_stylesheets(&self) -> Vec<Stylesheet> {
        let mut sheets: Vec<Stylesheet> = Vec::new();
        let mut current = empty_stylesheet();
        let mut current_rules: Vec<StyleRule> = Vec::new();
        let mut next_anonymous_layer = 0u32;

        for entry in &self.styles {
            match entry {
                UIStyleEntry::Inline(css) => {
                    let (parsed, _) = acacia_ui_style::parse_stylesheet_with_diagnostics(css);
                    let anon_base = next_anonymous_layer;
                    let mut max_anon = 0u32;
                    let remap = |layer: &[LayerSegment], max_anon: &mut u32| -> Vec<LayerSegment> {
                        layer
                            .iter()
                            .map(|seg| match seg {
                                LayerSegment::Named(name) => LayerSegment::Named(name.clone()),
                                LayerSegment::Anonymous(id) => {
                                    *max_anon = (*max_anon).max(id.saturating_add(1));
                                    LayerSegment::Anonymous(anon_base.saturating_add(*id))
                                }
                            })
                            .collect()
                    };
                    for decl in parsed.layer_order {
                        current.layer_order.push(LayerDeclaration {
                            path: remap(&decl.path, &mut max_anon),
                            condition: decl.condition,
                        });
                    }
                    for rule in parsed.rules {
                        let layer = remap(&rule.layer, &mut max_anon);
                        for selector in rule.selectors {
                            current_rules.push(StyleRule {
                                selectors: vec![selector],
                                condition: rule.condition.clone(),
                                containers: rule.containers.clone(),
                                layer: layer.clone(),
                                declarations: rule.declarations.clone(),
                            });
                        }
                    }
                    next_anonymous_layer = next_anonymous_layer.saturating_add(max_anon);
                    current.keyframes.extend(parsed.keyframes);
                    current.font_faces.extend(parsed.font_faces);
                }
                UIStyleEntry::Link(_) => {
                    current.rules = current_rules.into();
                    current_rules = Vec::new();
                    sheets.push(current);
                    sheets.push(empty_stylesheet());
                    current = empty_stylesheet();
                }
            }
        }
        current.rules = current_rules.into();
        sheets.push(current);
        sheets
    }

    /// Element authored as `acacia-id="name"` at document scope.
    pub fn element_by_local_id(&self, name: &str) -> Option<Uuid> {
        self.element_by_local_id_in(None, name)
    }

    /// Element authored as `acacia-id="name"` inside `instance` (or document scope for `None`).
    pub fn element_by_local_id_in(&self, instance: Option<Uuid>, name: &str) -> Option<Uuid> {
        self.nodes
            .iter()
            .find(|node| {
                node.instance.as_ref().map(|inst| inst.instance_root) == instance
                    && matches!(&node.kind, UINodeKind::Element(el) if el.local_id.as_deref() == Some(name))
            })
            .map(|node| node.id)
    }

    /// Writable text slots derived from authored children across the document.
    pub fn text_slots(&self) -> Vec<UITextSlotDef> {
        self.nodes
            .iter()
            .filter_map(|node| {
                let UINodeKind::Element(element) = &node.kind else {
                    return None;
                };
                let children = element.children.iter().map(|&child| {
                    let is_text = self
                        .node(child)
                        .is_some_and(|entry| matches!(entry.kind, UINodeKind::Text(_)));
                    (child, is_text)
                });
                writable_text_slot(children).map(|text| UITextSlotDef { element: node.id, text })
            })
            .collect()
    }

    /// Writable text slot of `element`, if any.
    pub fn text_slot(&self, element: Uuid) -> Option<UITextSlotDef> {
        let el = self.element(element)?;
        let children = el.children.iter().map(|&child| {
            let is_text = self
                .node(child)
                .is_some_and(|entry| matches!(entry.kind, UINodeKind::Text(_)));
            (child, is_text)
        });
        writable_text_slot(children).map(|text| UITextSlotDef { element, text })
    }

    /// Binding slot matching `id`.
    pub fn binding_slot(&self, id: UIBindingId) -> Option<&UIBindingSlotDef> {
        self.binding_slots.iter().find(|slot| slot.id == id)
    }

    /// Binding slot that `binding` draws from.
    pub fn binding_slot_of(&self, binding: &UIElementBinding) -> Option<&UIBindingSlotDef> {
        self.binding_slots.get(binding.slot as usize)
    }

    /// Every document binding driven by `id`, in document order.
    pub fn bindings_of(&self, id: UIBindingId) -> impl Iterator<Item = &UIElementBinding> {
        let slot = self
            .binding_slots
            .iter()
            .position(|slot| slot.id == id)
            .map(|index| index as u32);
        self.bindings.iter().filter(move |binding| Some(binding.slot) == slot)
    }
}

fn empty_stylesheet() -> Stylesheet {
    Stylesheet {
        rules: Vec::new().into(),
        keyframes: Vec::new(),
        font_faces: Vec::new(),
        layer_order: Vec::new(),
    }
}

#[cfg(test)]
#[path = "tests/node_document/mod.rs"]
mod tests;
