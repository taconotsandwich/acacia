//! Editor-owned state for Graph authoring sessions.
//!
//! The generic graph model is intentionally absent from runtime crates. This
//! module keeps source bytes, view state, and import feedback in the editor;
//! only domain compiler output crosses the runtime asset boundary.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use acacia_core::AssetId;
use acacia_graph::{
    GraphCommandOutcome, GraphDiagnostic, GraphDocument, GraphElementId, GraphSchema,
    GraphSourceDocument, GraphSourceError,
};

use crate::EditorTransactionId;
use crate::project::EditorProjectError;

#[derive(Clone, Debug, PartialEq)]
pub struct GraphViewState {
    pub pan: [f32; 2],
    pub zoom: f32,
    pub selection: BTreeSet<GraphElementId>,
    pub primary: Option<GraphElementId>,
}

impl Default for GraphViewState {
    fn default() -> Self {
        Self {
            pan: [0.0, 0.0],
            zoom: 1.0,
            selection: BTreeSet::new(),
            primary: None,
        }
    }
}

impl GraphViewState {
    pub fn set_selection(&mut self, element: Option<GraphElementId>, additive: bool) {
        if !additive {
            self.selection.clear();
        }
        if let Some(element) = element {
            if additive && !self.selection.insert(element) {
                self.selection.remove(&element);
                if self.primary == Some(element) {
                    self.primary = self.selection.iter().next_back().copied();
                }
            } else {
                self.selection.insert(element);
                self.primary = Some(element);
            }
        } else if !additive {
            self.primary = None;
        }
    }

    /// Replace (or, when `additive`, union into) the selection with a set of
    /// elements. Mirrors `set_selection`'s primary rule: a surviving primary is
    /// kept, otherwise the greatest remaining element becomes primary (the same
    /// `next_back` fallback `retain_existing` and the single-select toggle-off
    /// path already use). Unlike the single-element additive path this never
    /// toggles -- a marquee unions, so re-covering a selected element leaves it
    /// selected.
    pub fn set_selection_many(
        &mut self,
        elements: impl IntoIterator<Item = GraphElementId>,
        additive: bool,
    ) {
        if !additive {
            self.selection.clear();
        }
        for element in elements {
            self.selection.insert(element);
        }
        match self.primary {
            Some(primary) if self.selection.contains(&primary) => {}
            _ => self.primary = self.selection.iter().next_back().copied(),
        }
    }

    pub fn retain_existing(&mut self, document: &GraphDocument) {
        self.selection
            .retain(|element| document_contains_element(document, *element));
        if self
            .primary
            .is_some_and(|element| !self.selection.contains(&element))
        {
            self.primary = self.selection.iter().next_back().copied();
        }
    }

    pub fn set_viewport(&mut self, pan: [f32; 2], zoom: f32) {
        self.pan = pan;
        self.zoom = zoom.clamp(0.2, 4.0);
    }
}

fn document_contains_element(document: &GraphDocument, element: GraphElementId) -> bool {
    match element {
        GraphElementId::Node(id) => document.nodes.iter().any(|node| node.id == id),
        GraphElementId::Port(id) => document
            .nodes
            .iter()
            .flat_map(|node| &node.ports)
            .any(|port| port.id == id),
        GraphElementId::Edge(id) => document.edges.iter().any(|edge| edge.id == id),
        GraphElementId::Variable(id) => document.variables.iter().any(|item| item.id == id),
        GraphElementId::Group(id) => document.groups.iter().any(|item| item.id == id),
        GraphElementId::Note(id) => document.notes.iter().any(|item| item.id == id),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GraphImportState {
    NotAttempted,
    Imported,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphEditorSnapshot {
    pub asset_id: AssetId,
    pub source_path: PathBuf,
    pub source_hash: acacia_asset::Sha256Digest,
    pub revision: u64,
    pub document: GraphDocument,
    /// What the document's domain declares, when a loaded editor declares it.
    pub schema: Option<Arc<GraphSchema>>,
    pub view: GraphViewState,
    pub diagnostics: Vec<GraphDiagnostic>,
    pub import_state: GraphImportState,
}

/// Result metadata for one committed editor Graph gesture.
///
/// The transaction identity is shared with the editor history command and its
/// exact-byte filesystem journal. Callers can use `created` to select nodes or
/// edges allocated by a generic command without relying on source order.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphEditOutcome {
    pub transaction_id: EditorTransactionId,
    pub revision: u64,
    pub created: Vec<GraphElementId>,
    pub affected: Vec<GraphElementId>,
    pub import_state: GraphImportState,
}

/// One domain-owned entry in the Graph node creation palette.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GraphNodeCreateOption {
    pub kind: String,
    pub label: String,
    pub category: String,
}

impl GraphNodeCreateOption {
    pub fn new(
        kind: impl Into<String>,
        label: impl Into<String>,
        category: impl Into<String>,
    ) -> Self {
        Self {
            kind: kind.into(),
            label: label.into(),
            category: category.into(),
        }
    }
}

/// A document a new Graph asset can start as, from a domain's schema.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GraphTemplateOption {
    /// The template's descriptor key.
    pub key: String,
    pub label: String,
}

/// One selectable option for an enum-valued node property, returned by the pure
/// `graph_node_property_options` query. `value` is the option's full descriptor
/// key (the exact text the by-text property setter commits); `label` is its short
/// display label; `selected` marks the target node's current value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GraphEnumOption {
    pub value: String,
    pub label: String,
    pub selected: bool,
}

impl GraphEditOutcome {
    pub(crate) fn from_command_outcomes(
        transaction_id: EditorTransactionId,
        revision: u64,
        outcomes: &[GraphCommandOutcome],
        import_state: GraphImportState,
    ) -> Self {
        let mut created = Vec::new();
        let mut affected = Vec::new();
        for outcome in outcomes {
            extend_unique(&mut created, outcome.created.iter().copied());
            extend_unique(&mut affected, outcome.affected.iter().copied());
        }
        Self {
            transaction_id,
            revision,
            created,
            affected,
            import_state,
        }
    }
}

fn extend_unique(
    destination: &mut Vec<GraphElementId>,
    elements: impl IntoIterator<Item = GraphElementId>,
) {
    for element in elements {
        if !destination.contains(&element) {
            destination.push(element);
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum GraphAuthoringError {
    #[error(transparent)]
    Project(Box<EditorProjectError>),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Source(#[from] GraphSourceError),
    #[error(transparent)]
    SourceApply(#[from] acacia_graph::GraphDocumentApplyError),
    #[error(transparent)]
    Transaction(#[from] acacia_graph::GraphTransactionError),
    #[error("no Graph asset is open")]
    NoOpenGraph,
    #[error("asset id '{0}' is not a valid asset UUID")]
    InvalidAssetId(String),
    #[error("asset '{0}' is not a type = \"Graph\" .acaciadata source")]
    NotGraphAsset(String),
    #[error("Graph source changed outside this editor session: {0}")]
    ExternalSourceChange(String),
    #[error("Graph element id '{0}' is invalid")]
    InvalidElementId(String),
    #[error("Graph edit is invalid: {0}")]
    InvalidEdit(String),
}

impl From<EditorProjectError> for GraphAuthoringError {
    fn from(error: EditorProjectError) -> Self {
        Self::Project(Box::new(error))
    }
}

#[derive(Debug, Clone)]
pub(crate) struct GraphEditorSession {
    asset_id: AssetId,
    source_path: PathBuf,
    source: GraphSourceDocument,
    revision: u64,
    view: GraphViewState,
    diagnostics: Vec<GraphDiagnostic>,
    /// What the domain's editor reported for the current source, beyond the
    /// core rules.
    domain_diagnostics: Vec<GraphDiagnostic>,
    import_state: GraphImportState,
}

impl GraphEditorSession {
    pub(crate) fn new(
        asset_id: AssetId,
        source_path: PathBuf,
        source: GraphSourceDocument,
        import_state: GraphImportState,
    ) -> Self {
        let diagnostics = acacia_graph::validate_core(source.graph())
            .into_iter()
            .collect();
        Self {
            asset_id,
            source_path,
            source,
            revision: 0,
            view: GraphViewState::default(),
            diagnostics,
            domain_diagnostics: Vec::new(),
            import_state,
        }
    }

    pub(crate) fn asset_id(&self) -> AssetId {
        self.asset_id
    }

    pub(crate) fn source_path(&self) -> &Path {
        &self.source_path
    }

    pub(crate) fn source(&self) -> &GraphSourceDocument {
        &self.source
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn source_hash(&self) -> acacia_asset::Sha256Digest {
        acacia_asset::hash_bytes(self.source.source_bytes())
    }

    pub(crate) fn import_state(&self) -> &GraphImportState {
        &self.import_state
    }

    pub(crate) fn contains_element(&self, element: GraphElementId) -> bool {
        document_contains_element(self.source.graph(), element)
    }

    pub(crate) fn view_mut(&mut self) -> &mut GraphViewState {
        &mut self.view
    }

    pub(crate) fn replace_source(
        &mut self,
        source_path: PathBuf,
        source: GraphSourceDocument,
        revision: u64,
        import_state: GraphImportState,
    ) {
        self.view.retain_existing(source.graph());
        self.diagnostics = acacia_graph::validate_core(source.graph())
            .into_iter()
            .collect();
        self.domain_diagnostics.clear();
        self.source_path = source_path;
        self.source = source;
        self.revision = revision;
        self.import_state = import_state;
    }

    /// Replace what the domain's editor reports for the current source. One
    /// it reports that the core rules already do is shown once.
    pub(crate) fn set_domain_diagnostics(&mut self, diagnostics: Vec<GraphDiagnostic>) {
        self.domain_diagnostics = diagnostics
            .into_iter()
            .filter(|diagnostic| !self.diagnostics.contains(diagnostic))
            .collect();
    }

    pub(crate) fn snapshot(&self) -> GraphEditorSnapshot {
        GraphEditorSnapshot {
            asset_id: self.asset_id,
            source_path: self.source_path.clone(),
            source_hash: self.source_hash(),
            revision: self.revision,
            document: self.source.graph().clone(),
            schema: None,
            view: self.view.clone(),
            diagnostics: self
                .diagnostics
                .iter()
                .chain(&self.domain_diagnostics)
                .cloned()
                .collect(),
            import_state: self.import_state.clone(),
        }
    }
}
