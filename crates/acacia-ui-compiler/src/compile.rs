//! Compiling an authored document into the bytes a runtime mounts.

pub(crate) mod binding;
pub(crate) mod component;
mod elements;
mod expand;
mod panels;
mod slot;
mod styles;
pub(crate) mod template;

pub use elements::is_authoring_identity;

use acacia_ui_api::UIAuthoringManifest;
use acacia_ui_core::compiled::{
    CompiledBinding, CompiledBindingSlot, CompiledCollectionField, CompiledCollectionView, CompiledComponentInstance,
    CompiledFontFace, CompiledInstanceId, CompiledItemBinding, CompiledItemTemplate, CompiledKeyframes,
    CompiledLocalId, CompiledNode, CompiledNodeId, CompiledPackageElement, CompiledPackageRequirement, CompiledSource,
    CompiledSourceLocation, CompiledStringId, CompiledStringsBuilder, CompiledStyleRule, CompiledStylesheetLink,
    CompiledTextSlot, CompiledUIDocument, CompiledUIDocumentParts,
};

use crate::compile::component::{ComponentDefinitions, collect_definitions};
use crate::compile::slot::SlotFill;
use crate::compile::template::{ItemTemplateDefinitions, collect_item_templates};

use crate::diagnostic::{UICompileError, UICompileErrorKind, UICompileErrors};
use crate::source::{UISourceDocument, UISourceRange, parse_ui_source};

/// Compile the document authored at `document` into compiled bytes.
///
/// `manifest` is the assembled authoring inventory: it decides which elements
/// exist, which package owns each one, and which schema version the document
/// records. Compilation reports every problem it finds; a document that
/// compiles is a document a runtime with the same packages can mount.
pub fn compile_ui_document(
    document: &str,
    markup: &str,
    manifest: &UIAuthoringManifest,
) -> Result<CompiledUIDocument, UICompileErrors> {
    compile_ui_source(document, &parse_ui_source(markup), manifest)
}

/// Compile the document already parsed into `source`.
///
/// The parse and the compile are separate steps because a reader that means to
/// describe a document as well as compile it -- the editor asking what an
/// author may write, the importer reporting what is wrong -- reads one tree
/// rather than parsing the same markup again for each answer.
pub fn compile_ui_source(
    document: &str,
    source: &UISourceDocument,
    manifest: &UIAuthoringManifest,
) -> Result<CompiledUIDocument, UICompileErrors> {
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
    // Templates are compiled first: an element that repeats one names it, and
    // a name is resolved to the subgraph it already stands for rather than to
    // a promise a second pass keeps.
    builder.compile_item_templates(source);
    let root = builder.compile_node(source, source.html(), None);
    builder.compile_styles(source);
    builder.finish(root)
}

/// The tables one document is compiled into.
pub(crate) struct DocumentBuilder<'a> {
    pub(crate) manifest: &'a UIAuthoringManifest,
    pub(crate) document: String,
    pub(crate) strings: CompiledStringsBuilder,
    pub(crate) nodes: Vec<CompiledNode>,
    pub(crate) source_ranges: Vec<UISourceRange>,
    pub(crate) documents: Vec<String>,
    pub(crate) instances: Vec<CompiledComponentInstance>,
    pub(crate) components: ComponentDefinitions,
    /// Every `<template>` the document declares, read before compiling.
    pub(crate) templates: ItemTemplateDefinitions,
    /// The item template whose body is being compiled, when one is.
    ///
    /// Inside one, a binding attribute reads the record rather than naming a
    /// declared slot, so this is what tells the two apart.
    pub(crate) template: Option<u32>,
    pub(crate) expansion: Expansion,
    /// The expansions open around the current one, outermost first.
    pub(crate) enclosing: Vec<Expansion>,
    pub(crate) local_ids: Vec<CompiledLocalId>,
    /// The source element that declared each authored identity.
    ///
    /// A body is compiled once per use site, so the same element declares its
    /// identity again in every expansion. Remembering which element that was
    /// tells the copies apart from a second element claiming the same name.
    pub(crate) declared_ids: Vec<(CompiledStringId, Option<u32>, u32)>,
    pub(crate) text_slots: Vec<CompiledTextSlot>,
    /// Every binding name the document declares, in the order first bound.
    pub(crate) binding_slots: Vec<CompiledBindingSlot>,
    pub(crate) bindings: Vec<CompiledBinding>,
    pub(crate) item_templates: Vec<CompiledItemTemplate>,
    pub(crate) item_bindings: Vec<CompiledItemBinding>,
    pub(crate) collection_views: Vec<CompiledCollectionView>,
    pub(crate) tables: Vec<acacia_ui_core::compiled::table::CompiledTable>,
    pub(crate) collection_fields: Vec<CompiledCollectionField>,
    pub(crate) packages: Vec<CompiledPackageRequirement>,
    pub(crate) package_elements: Vec<CompiledPackageElement>,
    pub(crate) rules: Vec<CompiledStyleRule>,
    pub(crate) keyframes: Vec<CompiledKeyframes>,
    pub(crate) font_faces: Vec<CompiledFontFace>,
    pub(crate) layer_order: Vec<acacia_ui_style::LayerDeclaration>,
    pub(crate) next_anonymous_layer: u32,
    pub(crate) links: Vec<CompiledStylesheetLink>,
    pub(crate) errors: Vec<UICompileError>,
    /// Problems found before compiling, waiting to be reported in order.
    pub(crate) pending: Vec<(UISourceRange, UICompileErrorKind)>,
}

/// The component expansion whose body is being compiled.
///
/// One frame, swapped in and out around an expansion: everything compiled
/// while it stands belongs to that instance and reads its parameters. A frame
/// opened for projected content splits the two, taking its instance from the
/// component that holds the slot and everything else from the scope the
/// content was authored in.
#[derive(Clone, Debug, Default)]
pub(crate) struct Expansion {
    /// The instance every node compiled now belongs to.
    pub(crate) instance: Option<CompiledInstanceId>,
    /// What each parameter was bound to at the use site.
    pub(crate) arguments: Vec<(String, String)>,
    /// The components open on the expansion stack, outermost first.
    pub(crate) stack: Vec<String>,
    /// The content the use site supplied for each of the component's slots.
    pub(crate) fills: Vec<SlotFill>,
    /// Which enclosing expansion wrote that content.
    ///
    /// Projected content keeps the scope it was authored in -- its parameters,
    /// its open components and its own fills -- and takes only its place from
    /// the component that holds it.
    pub(crate) fills_scope: usize,
}

impl<'a> DocumentBuilder<'a> {
    pub(crate) fn new(document: &str, manifest: &'a UIAuthoringManifest) -> Self {
        Self {
            manifest,
            document: document.to_owned(),
            strings: CompiledStringsBuilder::new(),
            nodes: Vec::new(),
            source_ranges: Vec::new(),
            documents: vec![document.to_owned()],
            instances: Vec::new(),
            components: ComponentDefinitions::default(),
            templates: ItemTemplateDefinitions::default(),
            template: None,
            expansion: Expansion::default(),
            enclosing: Vec::new(),
            local_ids: Vec::new(),
            declared_ids: Vec::new(),
            text_slots: Vec::new(),
            binding_slots: Vec::new(),
            bindings: Vec::new(),
            item_templates: Vec::new(),
            item_bindings: Vec::new(),
            collection_views: Vec::new(),
            tables: Vec::new(),
            collection_fields: Vec::new(),
            packages: Vec::new(),
            package_elements: Vec::new(),
            rules: Vec::new(),
            keyframes: Vec::new(),
            font_faces: Vec::new(),
            layer_order: Vec::new(),
            next_anonymous_layer: 0,
            links: Vec::new(),
            errors: Vec::new(),
            pending: Vec::new(),
        }
    }

    /// Report what is wrong over `range`, once.
    ///
    /// A component body is compiled once per use site, so one mistake in it is
    /// found again at every use. The author wrote it once and reads it once:
    /// the same problem over the same source is the same problem.
    pub(crate) fn error(&mut self, range: UISourceRange, kind: UICompileErrorKind) {
        let error = UICompileError::over(range, kind).in_document(&self.documents[range.document as usize]);
        if self.errors.contains(&error) {
            return;
        }
        self.errors.push(error);
    }

    /// Open `frame`, keeping the one it stands inside.
    pub(crate) fn open_frame(&mut self, frame: Expansion) {
        let outer = std::mem::replace(&mut self.expansion, frame);
        self.enclosing.push(outer);
    }

    /// Close the frame the matching `open_frame` opened.
    pub(crate) fn close_frame(&mut self) {
        if let Some(outer) = self.enclosing.pop() {
            self.expansion = outer;
        }
    }

    /// The compiled document, or everything wrong with it.
    fn finish(mut self, root: Option<CompiledNodeId>) -> Result<CompiledUIDocument, UICompileErrors> {
        let name = self.document.clone();
        let Some(root) = root.filter(|_| self.errors.is_empty()) else {
            return Err(UICompileErrors::new(name, self.errors));
        };
        let document = self.strings.intern(&name);
        let locations = self
            .source_ranges
            .iter()
            .map(|range| CompiledSourceLocation {
                document: self.strings.intern(&self.documents[range.document as usize]),
                line: range.start,
            })
            .collect();
        let parts = CompiledUIDocumentParts {
            nodes: self.nodes,
            instances: self.instances,
            root,
            rules: self.rules,
            keyframes: self.keyframes,
            font_faces: self.font_faces,
            layer_order: self.layer_order,
            stylesheet_links: self.links,
            local_ids: self.local_ids,
            text_slots: self.text_slots,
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
            source: CompiledSource { document, locations },
            strings: self.strings.finish(),
        };
        CompiledUIDocument::new(parts).map_err(|error| {
            UICompileErrors::new(
                name,
                vec![UICompileError::at(0, UICompileErrorKind::InvalidDocument(error))],
            )
        })
    }
}

#[cfg(test)]
#[path = "tests/compile/mod.rs"]
mod tests;
