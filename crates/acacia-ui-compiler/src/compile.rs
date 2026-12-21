//! Compiling an authored HTML document into a `NodeAsset` UI node document.

pub(crate) mod binding;
pub(crate) mod component;
mod elements;
mod expand;
mod panels;
mod slot;
mod styles;
pub(crate) mod template;

pub use elements::is_authoring_identity;

use std::collections::HashMap;

use acacia_node::NodeAsset;
use acacia_ui_api::UIAuthoringManifest;
use acacia_ui_core::node_document::{
    UI_NODE_NAMESPACE, UIBindingSlotDef, UICollectionFieldDef, UICollectionViewDef, UIComponentInstanceMeta,
    UIElementBinding, UIItemBindingDef, UIItemTemplateDef, UINode, UINodeDocument, UINodeInstanceRef, UIPackageElement,
    UIPackageRequirement, UIStyleEntry, UITableDef,
};
use acacia_ui_style::Declaration;
use uuid::Uuid;

use crate::compile::component::{ComponentDefinitions, collect_definitions};
use crate::compile::slot::SlotFill;
use crate::compile::template::{ItemTemplateDefinitions, collect_item_templates};
use crate::diagnostic::{UICompileError, UICompileErrorKind, UICompileErrors};
use crate::source::{UISourceDocument, UISourceRange, parse_ui_source};

/// Compile the document authored at `document` into a [`NodeAsset`].
pub fn compile_ui_document(
    document: &str,
    markup: &str,
    manifest: &UIAuthoringManifest,
) -> Result<NodeAsset, UICompileErrors> {
    compile_ui_source(document, &parse_ui_source(markup), manifest)
}

/// Compile the document already parsed into `source` into a [`NodeAsset`].
pub fn compile_ui_source(
    document: &str,
    source: &UISourceDocument,
    manifest: &UIAuthoringManifest,
) -> Result<NodeAsset, UICompileErrors> {
    let doc = compile_ui_source_document(document, source, manifest)?;
    doc.to_node_asset().map_err(|error| {
        UICompileErrors::new(
            document.to_owned(),
            vec![UICompileError::at(0, UICompileErrorKind::InvalidDocument(error))],
        )
    })
}

/// Compile the document authored at `document` into a validated [`UINodeDocument`].
pub fn compile_ui_node_document(
    document: &str,
    markup: &str,
    manifest: &UIAuthoringManifest,
) -> Result<UINodeDocument, UICompileErrors> {
    compile_ui_source_document(document, &parse_ui_source(markup), manifest)
}

/// Compile the document already parsed into `source` into a validated [`UINodeDocument`].
pub fn compile_ui_source_document(
    document: &str,
    source: &UISourceDocument,
    manifest: &UIAuthoringManifest,
) -> Result<UINodeDocument, UICompileErrors> {
    let mut pending = Vec::new();
    if source.quirks {
        pending.push((UISourceRange::default(), UICompileErrorKind::MissingDoctype));
    }
    let components = collect_definitions(source, &mut pending);
    let templates = collect_item_templates(source, &mut pending);
    let mut builder = DocumentBuilder::new(document, manifest);
    builder.documents = source
        .documents()
        .iter()
        .map(|path| {
            if path.is_empty() {
                document.to_owned()
            } else {
                path.clone()
            }
        })
        .collect();
    if !source.imports_resolved {
        for index in source.elements_by_tag("link") {
            if source
                .attribute(index, "rel")
                .is_some_and(|rel| rel.eq_ignore_ascii_case("acacia-component"))
            {
                builder.error(
                    source.range(index).unwrap_or_default(),
                    UICompileErrorKind::InvalidSourceImport {
                        reason: "load linked component files before compiling this document".into(),
                    },
                );
            }
        }
    }
    builder.components = components;
    builder.templates = templates;
    builder.pending = pending;
    builder.drain_pending();
    builder.compile_item_templates(source);
    let root = builder.compile_node(source, source.html(), None);
    builder.compile_styles(source);
    builder.finish(root)
}

/// The tables one document is compiled into.
pub(crate) struct DocumentBuilder<'a> {
    pub(crate) manifest: &'a UIAuthoringManifest,
    pub(crate) document: String,
    pub(crate) nodes: Vec<UINode>,
    pub(crate) node_indices: HashMap<Uuid, usize>,
    pub(crate) inline_declarations: HashMap<Uuid, Vec<Declaration>>,
    pub(crate) source_ranges: HashMap<Uuid, UISourceRange>,
    pub(crate) next_node_seq: u32,
    pub(crate) documents: Vec<String>,
    pub(crate) instances: Vec<UIComponentInstanceMeta>,
    pub(crate) components: ComponentDefinitions,
    pub(crate) templates: ItemTemplateDefinitions,
    pub(crate) template: Option<u32>,
    pub(crate) expansion: Expansion,
    pub(crate) enclosing: Vec<Expansion>,
    pub(crate) declared_ids: Vec<(String, Option<u32>, u32)>,
    pub(crate) binding_slots: Vec<UIBindingSlotDef>,
    pub(crate) bindings: Vec<UIElementBinding>,
    pub(crate) item_templates: Vec<UIItemTemplateDef>,
    pub(crate) item_bindings: Vec<UIItemBindingDef>,
    pub(crate) collection_views: Vec<UICollectionViewDef>,
    pub(crate) tables: Vec<UITableDef>,
    pub(crate) collection_fields: Vec<UICollectionFieldDef>,
    pub(crate) packages: Vec<UIPackageRequirement>,
    pub(crate) package_elements: Vec<UIPackageElement>,
    pub(crate) styles: Vec<UIStyleEntry>,
    pub(crate) errors: Vec<UICompileError>,
    pub(crate) pending: Vec<(UISourceRange, UICompileErrorKind)>,
}

/// The component expansion whose body is being compiled.
#[derive(Clone, Debug, Default)]
pub(crate) struct Expansion {
    /// Instance root UUID of the current component expansion, if any.
    pub(crate) instance: Option<Uuid>,
    /// Canonical component source path (`"<doc>#<component>"`).
    pub(crate) source_path: Option<String>,
    /// Whether this expansion has already assigned its `instance_root` UUID to
    /// its first emitted node.
    pub(crate) has_emitted_root: bool,
    /// Per-instance ordinal for deterministic `source_node` UUIDs.
    pub(crate) local_seq: u32,
    /// What each parameter was bound to at the use site.
    pub(crate) arguments: Vec<(String, String)>,
    /// The components open on the expansion stack, outermost first.
    pub(crate) stack: Vec<String>,
    /// The content the use site supplied for each of the component's slots.
    pub(crate) fills: Vec<SlotFill>,
    /// Which enclosing expansion wrote that content.
    pub(crate) fills_scope: usize,
}

impl<'a> DocumentBuilder<'a> {
    pub(crate) fn new(document: &str, manifest: &'a UIAuthoringManifest) -> Self {
        Self {
            manifest,
            document: document.to_owned(),
            nodes: Vec::new(),
            node_indices: HashMap::new(),
            inline_declarations: HashMap::new(),
            source_ranges: HashMap::new(),
            next_node_seq: 0,
            documents: vec![document.to_owned()],
            instances: Vec::new(),
            components: ComponentDefinitions::default(),
            templates: ItemTemplateDefinitions::default(),
            template: None,
            expansion: Expansion::default(),
            enclosing: Vec::new(),
            declared_ids: Vec::new(),
            binding_slots: Vec::new(),
            bindings: Vec::new(),
            item_templates: Vec::new(),
            item_bindings: Vec::new(),
            collection_views: Vec::new(),
            tables: Vec::new(),
            collection_fields: Vec::new(),
            packages: Vec::new(),
            package_elements: Vec::new(),
            styles: Vec::new(),
            errors: Vec::new(),
            pending: Vec::new(),
        }
    }

    pub(crate) fn node(&self, id: Uuid) -> &UINode {
        let idx = self.node_indices[&id];
        &self.nodes[idx]
    }

    pub(crate) fn node_mut(&mut self, id: Uuid) -> &mut UINode {
        let idx = self.node_indices[&id];
        &mut self.nodes[idx]
    }

    /// Allocate a deterministic `NodeData.id` (using `acacia_node::remap_descendant_id`
    /// inside `<acacia-component>` node instances) and optional instance provenance.
    pub(crate) fn allocate_node_identity(&mut self, source_index: u32) -> (Uuid, Option<UINodeInstanceRef>) {
        if let Some(instance_root) = self.expansion.instance {
            let source_path = self.expansion.source_path.clone().unwrap_or_default();
            let seq = self.expansion.local_seq;
            self.expansion.local_seq += 1;
            let source_node = Uuid::new_v5(
                &UI_NODE_NAMESPACE,
                format!("component:{source_path}:src:{source_index}:{seq}").as_bytes(),
            );
            let is_root = !self.expansion.has_emitted_root;
            let id = if is_root {
                self.expansion.has_emitted_root = true;
                instance_root
            } else {
                acacia_node::remap_descendant_id(instance_root, source_node)
            };
            let instance_ref = UINodeInstanceRef {
                instance_root,
                source_path,
                source_node,
                is_root,
            };
            (id, Some(instance_ref))
        } else {
            let seq = self.next_node_seq;
            self.next_node_seq += 1;
            let id = Uuid::new_v5(
                &UI_NODE_NAMESPACE,
                format!("{}:node:{source_index}:{seq}", self.document).as_bytes(),
            );
            (id, None)
        }
    }

    pub(crate) fn error(&mut self, range: UISourceRange, kind: UICompileErrorKind) {
        let error = UICompileError::over(range, kind).in_document(&self.documents[range.document as usize]);
        if self.errors.contains(&error) {
            return;
        }
        self.errors.push(error);
    }

    pub(crate) fn open_frame(&mut self, frame: Expansion) {
        let outer = std::mem::replace(&mut self.expansion, frame);
        self.enclosing.push(outer);
    }

    pub(crate) fn close_frame(&mut self) {
        if let Some(outer) = self.enclosing.pop() {
            self.expansion = outer;
        }
    }

    fn finish(self, root: Option<Uuid>) -> Result<UINodeDocument, UICompileErrors> {
        let name = self.document.clone();
        let Some(root) = root.filter(|_| self.errors.is_empty()) else {
            return Err(UICompileErrors::new(name, self.errors));
        };
        let doc = UINodeDocument {
            root,
            nodes: self.nodes,
            instances: self.instances,
            styles: self.styles,
            binding_slots: self.binding_slots,
            bindings: self.bindings,
            item_templates: self.item_templates,
            item_bindings: self.item_bindings,
            collection_views: self.collection_views,
            tables: self.tables,
            collection_fields: self.collection_fields,
            packages: self.packages,
            package_elements: self.package_elements,
            manifest_digest: self.manifest.digest(),
            source_document: name.clone(),
        };
        doc.validate().map_err(|error| {
            UICompileErrors::new(
                name,
                vec![UICompileError::at(0, UICompileErrorKind::InvalidDocument(error))],
            )
        })?;
        Ok(doc)
    }
}

#[cfg(test)]
#[path = "tests/compile/mod.rs"]
mod tests;
