//! The compiled UI document: what an authored document becomes.
//!
//! A compiled document is the immutable half of a mounted UI. It holds the
//! authored topology, the normalized styles, the identities a consumer
//! addresses elements by, and the package requirements a runtime must satisfy
//! before it can mount. It holds no computed style, no layout, no dirty flags
//! and no runtime state: everything that changes while a document is on screen
//! belongs to the mounted instance, not here.
//!
//! Nothing in this module parses authored markup or CSS. Documents are built
//! by `acacia-ui-compiler` and validated here, so a document that exists is a
//! document whose every index resolves.

pub mod binding;
pub mod collection;
pub mod component;
pub mod error;
mod loader;
pub mod node;
pub mod package;
pub mod source;
pub mod strings;
pub mod style;
pub mod table;
pub mod text;
mod validate;
pub use loader::CompiledUIDocumentLoader;

use acacia_binary::typed_payload;
use acacia_core::{Asset, Resource};
use acacia_ui_api::{UIAuthoringDigest, UIBindingId};
use serde::{Deserialize, Serialize};

pub use binding::{
    CompiledBinding, CompiledBindingKind, CompiledBindingSlot, CompiledBindingSurface, CompiledBindingTarget,
    binding_attribute, binding_attributes, binding_inverts, binding_selection_mode, bound_property,
};
pub use collection::{
    CompiledCollectionField, CompiledCollectionView, CompiledItemBinding, CompiledItemSource, CompiledItemTemplate,
    INDEX_REFERENCE, ITEM_REFERENCE, KEY_REFERENCE,
};
pub use component::{CompiledComponentInstance, CompiledInstanceId};
pub use error::CompiledUIDocumentError;
pub use node::{CompiledAttribute, CompiledElement, CompiledLocalId, CompiledNode, CompiledNodeId, CompiledNodeKind};
pub use package::{CompiledPackageElement, CompiledPackageRequirement};
pub use source::{CompiledSource, CompiledSourceLocation};
pub use strings::{CompiledStringId, CompiledStrings, CompiledStringsBuilder};
pub use style::{
    CompiledFontFace, CompiledKeyframeBlock, CompiledKeyframes, CompiledStyleRule, CompiledStylesheetLink,
};
pub use text::{CompiledTextSlot, writable_text_slot};

/// The version of the compiled document schema.
///
/// Bytes written by a different version are rejected: a compiled document is
/// build output, and a stale one is rebuilt rather than interpreted.
///
/// Adding a longhand breaks nothing: a declaration is stored under its
/// property identifier, so documents written before the longhand existed still
/// read. Changing how an existing declaration is stored breaks them:
/// `compiled/declarations.txt` tracks both the schema version and every stored
/// declaration shape, and the importer's cache key follows its digest so stale
/// imports rebuild.
pub const COMPILED_UI_DOCUMENT_SCHEMA_VERSION: u32 = 5;

/// The tables a compiled document is made of.
///
/// This is the wire form and the only way to build a [`CompiledUIDocument`].
/// Filling it in is the compiler's job; validating it is this module's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompiledUIDocumentParts {
    /// Every string the document refers to.
    pub strings: CompiledStrings,
    /// Every node, in document order.
    pub nodes: Vec<CompiledNode>,
    /// Every component expansion, in expansion order.
    pub instances: Vec<CompiledComponentInstance>,
    /// The document's root element.
    pub root: CompiledNodeId,
    /// Every rule from the document's inline `<style>` blocks, in tree order:
    /// an imported component's rules sit where its
    /// `<link rel="acacia-component">` was written.
    pub rules: Vec<CompiledStyleRule>,
    /// Every `@keyframes` rule from the document's inline `<style>` blocks, in
    /// the same tree order as `rules`.
    pub keyframes: Vec<CompiledKeyframes>,
    /// Every `@font-face` rule from the document's inline `<style>` blocks, in
    /// the same tree order as `rules`.
    pub font_faces: Vec<CompiledFontFace>,
    /// Every `@layer` declaration from the document's inline `<style>` blocks,
    /// in the same tree order as `rules`.
    pub layer_order: Vec<acacia_ui_style::LayerDeclaration>,
    /// Every linked stylesheet, in tree order, each with its place among the
    /// inline styles.
    pub stylesheet_links: Vec<CompiledStylesheetLink>,
    /// Every authored `acacia-id`, in document order.
    pub local_ids: Vec<CompiledLocalId>,
    /// Every element whose text may be replaced.
    pub text_slots: Vec<CompiledTextSlot>,
    /// Every binding name the document declares, in the order first bound.
    pub binding_slots: Vec<CompiledBindingSlot>,
    /// Every compiled binding, in document order.
    pub bindings: Vec<CompiledBinding>,
    /// Every `<template>` the document declares, in authored order.
    pub item_templates: Vec<CompiledItemTemplate>,
    /// Every binding inside an item template, in template order.
    pub item_bindings: Vec<CompiledItemBinding>,
    /// Every element that projects a collection, in document order.
    pub collection_views: Vec<CompiledCollectionView>,
    pub tables: Vec<table::CompiledTable>,
    /// Every record field the document's templates read, in the order first
    /// read.
    pub collection_fields: Vec<CompiledCollectionField>,
    /// Every package this document needs.
    pub packages: Vec<CompiledPackageRequirement>,
    /// Every element an engine package owns.
    pub package_elements: Vec<CompiledPackageElement>,
    /// The authoring manifest this document was compiled against.
    pub manifest_digest: UIAuthoringDigest,
    /// Where each node was authored.
    pub source: CompiledSource,
}

/// A validated compiled document.
#[derive(Clone, Debug, PartialEq)]
pub struct CompiledUIDocument {
    parts: CompiledUIDocumentParts,
    bytes: std::sync::Arc<[u8]>,
}

impl Resource for CompiledUIDocument {}

impl Asset for CompiledUIDocument {
    const TYPE_NAME: &'static str = "acacia.uicore.compileduidocument";
}

/// The writer's view of a payload. Only an authoring build encodes one.
#[cfg(any(feature = "authoring", test))]
#[derive(Serialize)]
struct PayloadRef<'a> {
    schema_version: u32,
    document: &'a CompiledUIDocumentParts,
}

#[derive(Deserialize)]
struct Payload {
    schema_version: u32,
    document: CompiledUIDocumentParts,
}

impl CompiledUIDocument {
    /// Validate `parts` into a document.
    #[cfg(any(feature = "authoring", test))]
    pub fn new(parts: CompiledUIDocumentParts) -> Result<Self, CompiledUIDocumentError> {
        validate::validate(&parts)?;
        let bytes = typed_payload::encode(
            Self::TYPE_NAME,
            &PayloadRef {
                schema_version: COMPILED_UI_DOCUMENT_SCHEMA_VERSION,
                document: &parts,
            },
        )
        .map_err(CompiledUIDocumentError::Encode)?
        .into();
        Ok(Self { parts, bytes })
    }

    /// The document as the bytes an import writes.
    #[cfg(any(feature = "authoring", test))]
    pub fn to_bytes(&self) -> Vec<u8> {
        self.bytes.to_vec()
    }

    /// The validated compiled payload, retained for cross-world presentation.
    #[doc(hidden)]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The document `bytes` describe, or why they describe none.
    #[doc(hidden)]
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, CompiledUIDocumentError> {
        let (version, _) =
            typed_payload::decode_prefix::<u32>(Self::TYPE_NAME, bytes).map_err(CompiledUIDocumentError::Decode)?;
        if version != COMPILED_UI_DOCUMENT_SCHEMA_VERSION {
            return Err(CompiledUIDocumentError::UnsupportedSchemaVersion {
                found: version,
                expected: COMPILED_UI_DOCUMENT_SCHEMA_VERSION,
            });
        }
        let Payload {
            schema_version: _schema_version,
            document,
        } = typed_payload::decode(Self::TYPE_NAME, bytes).map_err(CompiledUIDocumentError::Decode)?;
        validate::validate(&document)?;
        Ok(Self {
            parts: document,
            bytes: bytes.into(),
        })
    }

    /// The document's string table.
    #[doc(hidden)]
    pub fn strings(&self) -> &CompiledStrings {
        &self.parts.strings
    }

    /// The string `id` names.
    pub fn string(&self, id: CompiledStringId) -> &str {
        self.parts.strings.get(id).unwrap_or_default()
    }

    /// Every node, in document order.
    #[doc(hidden)]
    pub fn nodes(&self) -> &[CompiledNode] {
        &self.parts.nodes
    }

    /// The node `id` names.
    #[doc(hidden)]
    pub fn node(&self, id: CompiledNodeId) -> Option<&CompiledNode> {
        self.parts.nodes.get(id.value() as usize)
    }

    /// The document's root element.
    #[doc(hidden)]
    pub fn root(&self) -> CompiledNodeId {
        self.parts.root
    }

    /// Every component expansion, in expansion order.
    pub fn instances(&self) -> &[CompiledComponentInstance] {
        &self.parts.instances
    }

    /// The component instance `id` names.
    #[doc(hidden)]
    pub fn instance(&self, id: CompiledInstanceId) -> Option<&CompiledComponentInstance> {
        self.parts.instances.get(id.value() as usize)
    }

    /// The projection path of `node`, outermost instance first.
    ///
    /// This is the identity scope a consumer addresses the node's element in:
    /// two copies of one authored element differ by the path, never by their
    /// position in a child array.
    #[doc(hidden)]
    pub fn instance_path(&self, node: CompiledNodeId) -> Vec<CompiledInstanceId> {
        let mut path = Vec::new();
        let mut next = self.node(node).and_then(|node| node.instance);
        while let Some(id) = next {
            path.push(id);
            next = self.instance(id).and_then(|instance| instance.parent);
        }
        path.reverse();
        path
    }

    /// The element `id` names, or `None` when it names a text node.
    pub fn element(&self, id: CompiledNodeId) -> Option<&CompiledElement> {
        match &self.node(id)?.kind {
            CompiledNodeKind::Element(element) => Some(element),
            CompiledNodeKind::Text(_) => None,
        }
    }

    /// The text `id` names, or `None` when it names an element.
    pub fn text(&self, id: CompiledNodeId) -> Option<&str> {
        match &self.node(id)?.kind {
            CompiledNodeKind::Text(text) => self.parts.strings.get(*text),
            CompiledNodeKind::Element(_) => None,
        }
    }

    /// Every compiled style rule, in tree order.
    #[doc(hidden)]
    pub fn rules(&self) -> &[CompiledStyleRule] {
        &self.parts.rules
    }

    /// Every `@keyframes` rule the document declares.
    #[doc(hidden)]
    pub fn keyframes(&self) -> &[CompiledKeyframes] {
        &self.parts.keyframes
    }

    /// Every `@font-face` rule the document declares.
    #[doc(hidden)]
    pub fn font_faces(&self) -> &[CompiledFontFace] {
        &self.parts.font_faces
    }

    /// Every `@layer` declaration the document makes, in tree order.
    #[doc(hidden)]
    pub fn layer_order(&self) -> &[acacia_ui_style::LayerDeclaration] {
        &self.parts.layer_order
    }

    /// Every linked stylesheet, in tree order, each with its place among the
    /// inline styles.
    #[doc(hidden)]
    pub fn stylesheet_links(&self) -> &[CompiledStylesheetLink] {
        &self.parts.stylesheet_links
    }

    /// Every authored `acacia-id`.
    #[doc(hidden)]
    pub fn local_ids(&self) -> &[CompiledLocalId] {
        &self.parts.local_ids
    }

    /// The element authored as `acacia-id="name"` at document scope.
    ///
    /// This answers for what the document itself named. An identity written in
    /// a component body belongs to each expansion of that body, so ask
    /// [`Self::element_by_local_id_in`] for what an instance holds.
    #[doc(hidden)]
    pub fn element_by_local_id(&self, name: &str) -> Option<CompiledNodeId> {
        self.element_by_local_id_in(None, name)
    }

    /// The element authored as `acacia-id="name"` inside `instance`, or
    /// at document scope for `None`.
    ///
    /// The instance is half the address: one authored identity inside a
    /// component body names one element in every expansion of it.
    #[doc(hidden)]
    pub fn element_by_local_id_in(&self, instance: Option<CompiledInstanceId>, name: &str) -> Option<CompiledNodeId> {
        self.parts
            .local_ids
            .iter()
            .find(|local_id| {
                self.parts.strings.get(local_id.name) == Some(name)
                    && self.node(local_id.element).and_then(|node| node.instance) == instance
            })
            .map(|local_id| local_id.element)
    }

    /// Every writable text slot.
    #[doc(hidden)]
    pub fn text_slots(&self) -> &[CompiledTextSlot] {
        &self.parts.text_slots
    }

    /// The writable text slot of `element`, or `None` when its content is not
    /// a slot a consumer may replace.
    #[doc(hidden)]
    pub fn text_slot(&self, element: CompiledNodeId) -> Option<&CompiledTextSlot> {
        self.parts.text_slots.iter().find(|slot| slot.element == element)
    }

    /// Every binding name the document declares.
    #[doc(hidden)]
    pub fn binding_slots(&self) -> &[CompiledBindingSlot] {
        &self.parts.binding_slots
    }

    /// The slot `id` names.
    ///
    /// This is how a consumer reaches a binding: it derives the identity from
    /// the name it was written against and finds the slot, so applying a value
    /// reads no authored attribute and parses no string.
    #[doc(hidden)]
    pub fn binding_slot(&self, id: UIBindingId) -> Option<&CompiledBindingSlot> {
        self.parts.binding_slots.iter().find(|slot| slot.id == id)
    }

    /// The slot `binding` draws its value from.
    #[doc(hidden)]
    pub fn binding_slot_of(&self, binding: &CompiledBinding) -> Option<&CompiledBindingSlot> {
        self.parts.binding_slots.get(binding.slot as usize)
    }

    /// Every compiled binding.
    #[doc(hidden)]
    pub fn bindings(&self) -> &[CompiledBinding] {
        &self.parts.bindings
    }

    /// Every binding one write to `id` drives, in document order.
    ///
    /// A name bound by several elements is one slot: the consumer writes it
    /// once and every element that carries it is driven by that write.
    #[doc(hidden)]
    pub fn bindings_of(&self, id: UIBindingId) -> impl Iterator<Item = &CompiledBinding> {
        let slot = self
            .parts
            .binding_slots
            .iter()
            .position(|slot| slot.id == id)
            .map(|index| index as u32);
        self.parts
            .bindings
            .iter()
            .filter(move |binding| Some(binding.slot) == slot)
    }

    /// Every package this document needs to mount.
    #[doc(hidden)]
    pub fn packages(&self) -> &[CompiledPackageRequirement] {
        &self.parts.packages
    }

    /// Every element an engine package owns.
    #[doc(hidden)]
    pub fn package_elements(&self) -> &[CompiledPackageElement] {
        &self.parts.package_elements
    }

    /// Every item template the document declares, in authored order.
    #[doc(hidden)]
    pub fn item_templates(&self) -> &[CompiledItemTemplate] {
        &self.parts.item_templates
    }

    /// Every binding inside an item template.
    #[doc(hidden)]
    pub fn item_bindings(&self) -> &[CompiledItemBinding] {
        &self.parts.item_bindings
    }

    /// Every element that projects a collection.
    pub fn tables(&self) -> &[table::CompiledTable] {
        &self.parts.tables
    }

    #[doc(hidden)]
    pub fn collection_views(&self) -> &[CompiledCollectionView] {
        &self.parts.collection_views
    }

    /// Every record field the document's templates read.
    #[doc(hidden)]
    pub fn collection_fields(&self) -> &[CompiledCollectionField] {
        &self.parts.collection_fields
    }

    /// The authoring manifest this document was compiled against.
    #[doc(hidden)]
    pub fn manifest_digest(&self) -> UIAuthoringDigest {
        self.parts.manifest_digest
    }

    /// Where each node was authored.
    pub fn source(&self) -> &CompiledSource {
        &self.parts.source
    }
}

#[cfg(test)]
#[path = "tests/compiled/mod.rs"]
mod tests;
