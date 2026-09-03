//! Compiling an authored document into the bytes a runtime mounts.

pub(crate) mod component;
mod elements;
mod expand;
mod styles;

pub use elements::is_authoring_identity;

use acacia_ui_api::UiAuthoringManifest;
use acacia_ui_core::compiled::{
    CompiledBinding, CompiledComponentInstance, CompiledInstanceId, CompiledKeyframes,
    CompiledLocalId, CompiledNode, CompiledNodeId, CompiledPackageElement,
    CompiledPackageRequirement, CompiledSource, CompiledStringId, CompiledStringsBuilder,
    CompiledStyleRule, CompiledTextSlot, CompiledUiDocument, CompiledUiDocumentParts,
};

use crate::compile::component::{collect_definitions, ComponentDefinitions};

use crate::diagnostic::{UiCompileError, UiCompileErrorKind, UiCompileErrors};
use crate::source::parse_ui_source;

/// Compile the document authored at `document` into compiled bytes.
///
/// `manifest` is the assembled authoring inventory: it decides which elements
/// exist, which package owns each one, and which schema version the document
/// records. Compilation reports every problem it finds; a document that
/// compiles is a document a runtime with the same packages can mount.
pub fn compile_ui_document(
    document: &str,
    markup: &str,
    manifest: &UiAuthoringManifest,
) -> Result<CompiledUiDocument, UiCompileErrors> {
    let source = parse_ui_source(markup);
    let mut pending = Vec::new();
    let components = collect_definitions(&source, &mut pending);
    let mut builder = DocumentBuilder::new(document, manifest);
    builder.components = components;
    builder.pending = pending;
    builder.drain_pending();
    let root = builder.compile_node(&source, source.body(), None);
    builder.compile_styles(&source);
    builder.finish(root)
}

/// The tables one document is compiled into.
pub(crate) struct DocumentBuilder<'a> {
    pub(crate) manifest: &'a UiAuthoringManifest,
    pub(crate) document: String,
    pub(crate) strings: CompiledStringsBuilder,
    pub(crate) nodes: Vec<CompiledNode>,
    pub(crate) lines: Vec<u32>,
    pub(crate) instances: Vec<CompiledComponentInstance>,
    pub(crate) components: ComponentDefinitions,
    pub(crate) expansion: Expansion,
    pub(crate) local_ids: Vec<CompiledLocalId>,
    pub(crate) text_slots: Vec<CompiledTextSlot>,
    pub(crate) bindings: Vec<CompiledBinding>,
    pub(crate) packages: Vec<CompiledPackageRequirement>,
    pub(crate) package_elements: Vec<CompiledPackageElement>,
    pub(crate) rules: Vec<CompiledStyleRule>,
    pub(crate) keyframes: Vec<CompiledKeyframes>,
    pub(crate) links: Vec<CompiledStringId>,
    pub(crate) errors: Vec<UiCompileError>,
    /// Problems found before compiling, waiting to be reported in order.
    pub(crate) pending: Vec<(u32, UiCompileErrorKind)>,
}

/// The component expansion whose body is being compiled.
///
/// One frame, swapped in and out around an expansion: everything compiled
/// while it stands belongs to that instance and reads its parameters.
#[derive(Debug, Default)]
pub(crate) struct Expansion {
    /// The instance every node compiled now belongs to.
    pub(crate) instance: Option<CompiledInstanceId>,
    /// What each parameter was bound to at the use site.
    pub(crate) arguments: Vec<(String, String)>,
    /// The components open on the expansion stack, outermost first.
    pub(crate) stack: Vec<String>,
}

impl<'a> DocumentBuilder<'a> {
    pub(crate) fn new(document: &str, manifest: &'a UiAuthoringManifest) -> Self {
        Self {
            manifest,
            document: document.to_owned(),
            strings: CompiledStringsBuilder::new(),
            nodes: Vec::new(),
            lines: Vec::new(),
            instances: Vec::new(),
            components: ComponentDefinitions::default(),
            expansion: Expansion::default(),
            local_ids: Vec::new(),
            text_slots: Vec::new(),
            bindings: Vec::new(),
            packages: Vec::new(),
            package_elements: Vec::new(),
            rules: Vec::new(),
            keyframes: Vec::new(),
            links: Vec::new(),
            errors: Vec::new(),
            pending: Vec::new(),
        }
    }

    pub(crate) fn error(&mut self, line: u32, kind: UiCompileErrorKind) {
        self.errors.push(UiCompileError::at(line, kind));
    }

    /// The compiled document, or everything wrong with it.
    fn finish(
        mut self,
        root: Option<CompiledNodeId>,
    ) -> Result<CompiledUiDocument, UiCompileErrors> {
        let name = self.document.clone();
        let Some(root) = root.filter(|_| self.errors.is_empty()) else {
            return Err(UiCompileErrors::new(name, self.errors));
        };
        let document = self.strings.intern(&name);
        let parts = CompiledUiDocumentParts {
            nodes: self.nodes,
            instances: self.instances,
            root,
            rules: self.rules,
            keyframes: self.keyframes,
            stylesheet_links: self.links,
            local_ids: self.local_ids,
            text_slots: self.text_slots,
            bindings: self.bindings,
            packages: self.packages,
            package_elements: self.package_elements,
            manifest_digest: self.manifest.digest(),
            source: CompiledSource {
                document,
                lines: self.lines,
            },
            strings: self.strings.finish(),
        };
        CompiledUiDocument::new(parts).map_err(|error| {
            UiCompileErrors::new(
                name,
                vec![UiCompileError::at(
                    0,
                    UiCompileErrorKind::InvalidDocument(error),
                )],
            )
        })
    }
}

#[cfg(test)]
#[path = "tests/compile/mod.rs"]
mod tests;
