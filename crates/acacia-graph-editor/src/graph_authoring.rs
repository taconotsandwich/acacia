//! Editor-owned state for Graph authoring sessions.
//!
//! The generic graph model is intentionally absent from runtime crates. This
//! module keeps source bytes, view state, and import feedback in the editor;
//! only domain compiler output crosses the runtime asset boundary.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::GraphSessionId;
use acacia_core::AssetId;
use acacia_graph::{
    GraphCommandOutcome, GraphDiagnostic, GraphDocument, GraphElementId, GraphId, GraphSchema, GraphSourceDocument,
    GraphSourceError, NodeId,
};

use acacia_editor::EditorTransactionId;
use acacia_editor::project::EditorProjectError;

#[derive(Clone, Debug, PartialEq)]
pub struct GraphViewState {
    pub pan: [f32; 2],
    pub zoom: f32,
    pub selection: BTreeSet<GraphElementId>,
    pub primary: Option<GraphElementId>,
    /// The nodes whose nested regions the view stands in, outermost first.
    /// Empty at the top level. The fields above describe the innermost one.
    pub region: Vec<NodeId>,
    /// How the view stood in each region it has left, by the region's node,
    /// `None` being the top level. An entry outlives its node, because undo and
    /// redo can bring the node back.
    left: BTreeMap<Option<NodeId>, RegionView>,
}

/// How a view stood in a region when it left.
#[derive(Clone, Debug, PartialEq)]
struct RegionView {
    pan: [f32; 2],
    zoom: f32,
    selection: BTreeSet<GraphElementId>,
    primary: Option<GraphElementId>,
}

impl Default for GraphViewState {
    fn default() -> Self {
        Self {
            pan: [0.0, 0.0],
            zoom: 1.0,
            selection: BTreeSet::new(),
            primary: None,
            region: Vec::new(),
            left: BTreeMap::new(),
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
    pub fn set_selection_many(&mut self, elements: impl IntoIterator<Item = GraphElementId>, additive: bool) {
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

    /// Keep only what `document` still holds where the view stands. A region
    /// the document no longer holds leaves the view in its nearest ancestor that
    /// it does.
    pub fn retain_existing(&mut self, document: &GraphDocument) {
        let depth = valid_region_depth(document, &self.region);
        if depth < self.region.len() {
            self.switch_region(self.region[..depth].to_vec());
        }
        let region = self.region.last().copied();
        self.selection
            .retain(|element| region_holds(document, region, *element));
        if self.primary.is_some_and(|element| !self.selection.contains(&element)) {
            self.primary = self.selection.iter().next_back().copied();
        }
    }

    pub fn set_viewport(&mut self, pan: [f32; 2], zoom: f32) {
        let mut viewport = crate::geometry::GraphViewport::new(self.pan, self.zoom);
        viewport.set_clamped(pan, zoom, 0.2, 4.0);
        self.pan = viewport.pan;
        self.zoom = viewport.zoom;
    }

    /// Stand in `region`, restoring how the view stood there when it left.
    pub(crate) fn stand_in_region(&mut self, region: Vec<NodeId>, document: &GraphDocument) {
        self.switch_region(region);
        self.retain_existing(document);
    }

    fn switch_region(&mut self, region: Vec<NodeId>) {
        if region == self.region {
            return;
        }
        let leaving = RegionView {
            pan: self.pan,
            zoom: self.zoom,
            selection: std::mem::take(&mut self.selection),
            primary: self.primary.take(),
        };
        self.left.insert(self.region.last().copied(), leaving);
        let entering = self.left.get(&region.last().copied()).cloned();
        let default = Self::default();
        self.pan = entering.as_ref().map_or(default.pan, |view| view.pan);
        self.zoom = entering.as_ref().map_or(default.zoom, |view| view.zoom);
        if let Some(view) = entering {
            self.selection = view.selection;
            self.primary = view.primary;
        }
        self.region = region;
    }
}

/// How many steps of `region` the document still holds, each node directly
/// inside the one before it.
fn valid_region_depth(document: &GraphDocument, region: &[NodeId]) -> usize {
    let mut parent = None;
    region
        .iter()
        .take_while(|id| {
            let holds = document.node(**id).is_some_and(|node| node.parent == parent);
            parent = Some(**id);
            holds
        })
        .count()
}

/// Whether `element` stands in `region`. Variables belong to the whole graph;
/// groups and notes only to its top level.
fn region_holds(document: &GraphDocument, region: Option<NodeId>, element: GraphElementId) -> bool {
    let inside = |id: NodeId| document.node(id).is_some_and(|node| node.parent == region);
    match element {
        GraphElementId::Node(id) => inside(id),
        GraphElementId::Port(id) => document.port(id).is_some_and(|(node, _)| inside(node.id)),
        GraphElementId::Edge(id) => document
            .edges
            .iter()
            .any(|edge| edge.id == id && inside(edge.from.node) && inside(edge.to.node)),
        GraphElementId::Variable(id) => document.variables.iter().any(|item| item.id == id),
        GraphElementId::Group(id) => region.is_none() && document.groups.iter().any(|item| item.id == id),
        GraphElementId::Note(id) => region.is_none() && document.notes.iter().any(|item| item.id == id),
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

impl GraphEditorSnapshot {
    /// The part of the document the view stands in: the nodes directly inside
    /// its region and the edges between them, with groups and notes at the top
    /// level. Everything else keeps its place in `document`.
    pub fn region_document(&self) -> Cow<'_, GraphDocument> {
        let region = self.view.region.last().copied();
        if region.is_none() && self.document.nodes.iter().all(|node| node.parent.is_none()) {
            return Cow::Borrowed(&self.document);
        }
        let mut document = self.document.clone();
        document.nodes.retain(|node| node.parent == region);
        let nodes = document.nodes.iter().map(|node| node.id).collect::<HashSet<_>>();
        document
            .edges
            .retain(|edge| nodes.contains(&edge.from.node) && nodes.contains(&edge.to.node));
        if region.is_some() {
            document.groups.clear();
            document.notes.clear();
        }
        Cow::Owned(document)
    }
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
    pub fn new(kind: impl Into<String>, label: impl Into<String>, category: impl Into<String>) -> Self {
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

/// Summary of one open graph session returned by `open_sessions`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GraphSessionSummary {
    pub session_id: GraphSessionId,
    pub asset_id: AssetId,
    pub source_path: PathBuf,
    pub domain: String,
    pub revision: u64,
    pub active: bool,
}

/// Outcome of executing a domain context action through the editor session.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphContextActionExecution {
    pub edit: Option<GraphEditOutcome>,
    pub open_asset: Option<AssetId>,
    pub reveal_node: Option<(GraphId, NodeId)>,
    pub message: Option<String>,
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

fn extend_unique(destination: &mut Vec<GraphElementId>, elements: impl IntoIterator<Item = GraphElementId>) {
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
    IO(#[from] std::io::Error),
    #[error(transparent)]
    GraphSource(#[from] GraphSourceError),
    #[error(transparent)]
    SourceApply(#[from] acacia_graph::GraphDocumentApplyError),
    #[error(transparent)]
    Transaction(#[from] acacia_graph::GraphTransactionError),
    #[error("no Graph asset is open")]
    NoOpenGraph,
    #[error("graph session '{0}' is not open")]
    UnknownSession(GraphSessionId),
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
        let diagnostics = acacia_graph::validate_core(source.graph()).into_iter().collect();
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

    /// Whether `element` stands in the region the view stands in.
    pub(crate) fn view_holds(&self, element: GraphElementId) -> bool {
        region_holds(self.source.graph(), self.region(), element)
    }

    pub(crate) fn view_mut(&mut self) -> &mut GraphViewState {
        &mut self.view
    }

    /// The node whose region the view stands in, `None` at the top level.
    pub(crate) fn region(&self) -> Option<NodeId> {
        self.view.region.last().copied()
    }

    pub(crate) fn region_path(&self) -> &[NodeId] {
        &self.view.region
    }

    pub(crate) fn stand_in_region(&mut self, region: Vec<NodeId>) {
        self.view.stand_in_region(region, self.source.graph());
    }

    pub(crate) fn replace_source(
        &mut self,
        source_path: PathBuf,
        source: GraphSourceDocument,
        revision: u64,
        import_state: GraphImportState,
    ) {
        self.view.retain_existing(source.graph());
        self.diagnostics = acacia_graph::validate_core(source.graph()).into_iter().collect();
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
