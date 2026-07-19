use std::collections::{BTreeMap, BTreeSet};

use acacia_api_desc::DescriptorKey;
#[cfg(feature = "editor-package-acacia-render")]
use acacia_graph::GraphPort;
use acacia_graph::{
    descriptor, CoalesceKey, EdgeId, GraphCommand, GraphEdge, GraphElementId, GraphEndpoint,
    GraphNode, GraphTransaction, GraphTransactionError, GraphValue, NodeId, PortCapacity,
    PortDirection, PortId,
};

use super::{
    project, EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorService,
};
use crate::graph_authoring::{
    GraphAuthoringError, GraphEditOutcome, GraphEditorSession, GraphEditorSnapshot,
    GraphEnumOption, GraphImportState, GraphNodeCreateOption,
};
use crate::state::AssetLifecycleState;
use crate::EditorHistoryReplay;

const GRAPH_REFRESH_HINTS: &[EditorRefreshHint] = &[
    EditorRefreshHint::Assets,
    EditorRefreshHint::Inspector,
    EditorRefreshHint::Console,
    EditorRefreshHint::History,
];

impl EditorService {
    /// Snapshot the currently open authored Graph, if the selected asset is a
    /// `type = "Graph"` source. The snapshot is a clone so render projections
    /// cannot mutate editor authoring state behind the transaction boundary.
    pub fn graph_snapshot(&self) -> Option<GraphEditorSnapshot> {
        self.graph_session
            .as_ref()
            .map(GraphEditorSession::snapshot)
    }

    /// Domain-owned node palette for the open Graph. Unknown domains expose
    /// kinds already present in the document until their package installs a
    /// richer schema provider; the shell never hard-codes domain descriptors.
    pub fn graph_node_create_options(&self) -> Vec<GraphNodeCreateOption> {
        let Some(session) = self.graph_session.as_ref() else {
            return Vec::new();
        };
        let graph = session.source().graph();
        if graph.domain.key.as_str() == "acacia.shader" {
            return shader_graph_create_options();
        }
        let mut options = BTreeMap::<String, GraphNodeCreateOption>::new();
        for node in &graph.nodes {
            let kind = node.kind.key.to_string();
            options.entry(kind.clone()).or_insert_with(|| {
                GraphNodeCreateOption::new(
                    kind,
                    descriptor_display_label(node.kind.key.as_str()),
                    "Graph",
                )
            });
        }
        options.into_values().collect()
    }

    /// The selectable options for an enum-valued node property in the open Graph.
    ///
    /// Pure read-only query: it collects the distinct `GraphValue::Enum` values
    /// authored for `property` across every node in the open document (always
    /// including the target node's current value, which is flagged `selected`),
    /// sorted by descriptor key for a stable popover order. Like
    /// `graph_node_create_options` this degrades to what the document already
    /// carries when no domain schema provider is installed -- the shell never
    /// hard-codes domain descriptors. Returns an empty vec when no graph is open,
    /// the node or property id is invalid or unknown, or the property is not an
    /// enum, so a bad id simply never opens the popover. Never commits,
    /// transacts, or reprojects.
    pub fn graph_node_property_options(&self, node: &str, property: &str) -> Vec<GraphEnumOption> {
        let Ok(node_id) = node.parse::<NodeId>() else {
            return Vec::new();
        };
        let Ok(property_key) = DescriptorKey::new(property) else {
            return Vec::new();
        };
        let Some(session) = self.graph_session.as_ref() else {
            return Vec::new();
        };
        let graph = session.source().graph();
        let Some(GraphValue::Enum(current)) = graph
            .node(node_id)
            .and_then(|node| node.properties.get(&property_key))
        else {
            return Vec::new();
        };
        let mut values = BTreeSet::<DescriptorKey>::new();
        values.insert(current.clone());
        for node in &graph.nodes {
            if let Some(GraphValue::Enum(value)) = node.properties.get(&property_key) {
                values.insert(value.clone());
            }
        }
        values
            .into_iter()
            .map(|value| GraphEnumOption {
                selected: &value == current,
                label: descriptor_display_label(value.as_str()),
                value: value.to_string(),
            })
            .collect()
    }

    /// Select and open a Graph source. Ordinary runtime assets cannot be opened
    /// through this route even when they were compiled from a Graph.
    pub fn open_graph_asset(&mut self, asset_id: &str) -> EditorCommandResult {
        self.state.select_asset(asset_id);
        match self.open_graph_session(asset_id, false) {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Opened Graph asset {asset_id}."),
                "graph",
                GRAPH_REFRESH_HINTS.to_vec(),
            ),
            Err(error) => self.report_graph_error("Open Graph failed", error),
        }
    }

    /// Reload the selected Graph from disk. This is the explicit recovery path
    /// after an external-source conflict and deliberately keeps only transient
    /// view state, never an obsolete authored model.
    pub fn reload_graph_asset(&mut self) -> EditorCommandResult {
        let Some(asset_id) = self
            .graph_session
            .as_ref()
            .map(|session| session.asset_id().to_string())
        else {
            return self
                .report_graph_error("Reload Graph failed", GraphAuthoringError::NoOpenGraph);
        };
        match self.open_graph_session(&asset_id, true) {
            Ok(()) => EditorCommandResult::succeeded(
                format!("Reloaded Graph asset {asset_id}."),
                "graph",
                GRAPH_REFRESH_HINTS.to_vec(),
            ),
            Err(error) => self.report_graph_error("Reload Graph failed", error),
        }
    }

    /// Synchronize the editor Graph session with the selected asset. Selecting
    /// a non-Graph asset closes the authoring session; it does not expose a
    /// mutation API for compiled runtime assets.
    pub fn sync_selected_graph(&mut self) -> EditorCommandResult {
        let selected = self.state.snapshot().selected_asset_id;
        match self.sync_graph_for_selected_asset(&selected) {
            Ok(true) => EditorCommandResult::succeeded(
                format!("Synchronized Graph asset {selected}."),
                "graph",
                GRAPH_REFRESH_HINTS.to_vec(),
            ),
            Ok(false) => EditorCommandResult::no_op(
                "The selected asset is not an authored Graph.",
                "graph",
                GRAPH_REFRESH_HINTS.to_vec(),
            ),
            Err(error) => self.report_graph_error("Graph synchronization failed", error),
        }
    }

    pub fn close_graph_asset(&mut self) -> EditorCommandResult {
        let had_session = self.graph_session.take().is_some();
        if had_session {
            EditorCommandResult::succeeded(
                "Closed Graph asset.",
                "graph",
                GRAPH_REFRESH_HINTS.to_vec(),
            )
        } else {
            EditorCommandResult::no_op(
                "No Graph asset is open.",
                "graph",
                GRAPH_REFRESH_HINTS.to_vec(),
            )
        }
    }

    /// Apply a batch as one Graph transaction and one exact-byte editor history
    /// entry. UI gestures should accumulate preview motion locally and commit a
    /// single batch on pointer release.
    pub fn apply_graph_commands(
        &mut self,
        label: impl Into<String>,
        commands: Vec<GraphCommand>,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let label = label.into();
        if label.trim().is_empty() {
            return (
                self.report_graph_error(
                    "Graph edit failed",
                    GraphAuthoringError::InvalidEdit(
                        "transaction label cannot be empty".to_string(),
                    ),
                ),
                None,
            );
        }

        let Some(session) = self.graph_session.as_ref() else {
            return (
                self.report_graph_error("Graph edit failed", GraphAuthoringError::NoOpenGraph),
                None,
            );
        };
        let asset_id = session.asset_id();
        let source_path = session.source_path().to_path_buf();
        let source_bytes = session.source().source_bytes().to_vec();
        let revision = session.revision();
        let document = session.source().graph().clone();

        let mut transaction =
            match GraphTransaction::begin(&document, revision, label, CoalesceKey::none()) {
                Ok(transaction) => transaction,
                Err(error) => {
                    return (
                        self.report_graph_error("Graph edit failed", error.into()),
                        None,
                    )
                }
            };
        let command_outcomes = match transaction.apply_all(commands) {
            Ok(outcomes) => outcomes,
            Err(error) => {
                return (
                    self.report_graph_error("Graph edit failed", error.into()),
                    None,
                )
            }
        };
        let commit = match transaction.commit() {
            Ok(commit) => commit,
            Err(GraphTransactionError::NoChanges) => {
                return (
                    EditorCommandResult::no_op(
                        "Graph edit made no changes.",
                        "graph",
                        GRAPH_REFRESH_HINTS.to_vec(),
                    ),
                    None,
                )
            }
            Err(error) => {
                return (
                    self.report_graph_error("Graph edit failed", error.into()),
                    None,
                )
            }
        };

        let committed = match project::commit_graph_edit_journaled(
            &mut self.state,
            asset_id,
            &source_path,
            &source_bytes,
            commit.transaction,
            commit.label.clone(),
            commit.after(),
        ) {
            Ok(committed) => committed,
            Err(error) => return (self.report_graph_error("Graph edit failed", error), None),
        };

        let transaction_id = committed.operation.transaction_id;
        let import_state = committed.import_state.clone();
        self.asset_journal.push(committed.operation);
        if let Some(session) = self.graph_session.as_mut() {
            session.replace_source(
                source_path,
                committed.source,
                commit.revision_after,
                import_state.clone(),
            );
        }
        let outcome = GraphEditOutcome::from_command_outcomes(
            transaction_id,
            commit.revision_after,
            &command_outcomes,
            import_state.clone(),
        );

        let message = match &import_state {
            GraphImportState::Failed(error) => {
                let message = format!(
                    "Saved Graph source, but runtime import failed; any last-good artifact was retained: {error}"
                );
                self.state.report_warn(&message, "graph");
                message
            }
            GraphImportState::Imported | GraphImportState::NotAttempted => {
                format!("Committed Graph edit {}.", commit.label)
            }
        };
        (
            EditorCommandResult::succeeded(message, "graph", GRAPH_REFRESH_HINTS.to_vec()),
            Some(outcome),
        )
    }

    pub fn move_graph_nodes(
        &mut self,
        label: impl Into<String>,
        positions: BTreeMap<NodeId, [f32; 2]>,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        self.apply_graph_commands(label, vec![GraphCommand::MoveNodes { positions }])
    }

    pub fn delete_graph_elements(
        &mut self,
        elements: Vec<GraphElementId>,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        self.apply_graph_commands(
            "Delete Graph elements",
            vec![GraphCommand::DeleteElements { elements }],
        )
    }

    pub fn set_graph_node_property(
        &mut self,
        node: NodeId,
        property: DescriptorKey,
        value: Option<GraphValue>,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        self.apply_graph_commands(
            "Set Graph node property",
            vec![GraphCommand::SetNodeProperty {
                node,
                property,
                value,
            }],
        )
    }

    /// Parse a control value according to the property's existing GraphValue
    /// variant, then commit it through the normal authored transaction. This is
    /// the explicit bridge used by arbitrary HTML controls; DOM state is never
    /// treated as source-of-truth or serialized implicitly.
    pub fn set_graph_node_property_by_text(
        &mut self,
        node: &str,
        property: &str,
        value: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let node = match node.parse::<NodeId>() {
            Ok(node) => node,
            Err(_) => {
                return (
                    self.report_graph_error(
                        "Graph property edit failed",
                        GraphAuthoringError::InvalidElementId(node.to_string()),
                    ),
                    None,
                )
            }
        };
        let property = match DescriptorKey::new(property) {
            Ok(property) => property,
            Err(error) => {
                return (
                    self.report_graph_error(
                        "Graph property edit failed",
                        GraphAuthoringError::InvalidEdit(error.to_string()),
                    ),
                    None,
                )
            }
        };
        let Some(session) = self.graph_session.as_ref() else {
            return (
                self.report_graph_error(
                    "Graph property edit failed",
                    GraphAuthoringError::NoOpenGraph,
                ),
                None,
            );
        };
        let Some(node_model) = session.source().graph().node(node) else {
            return (
                self.report_graph_error(
                    "Graph property edit failed",
                    GraphAuthoringError::InvalidElementId(node.to_string()),
                ),
                None,
            );
        };
        let Some(current) = node_model.properties.get(&property) else {
            return (
                self.report_graph_error(
                    "Graph property edit failed",
                    GraphAuthoringError::InvalidEdit(format!(
                        "node {node} has no authored property '{property}'"
                    )),
                ),
                None,
            );
        };
        let parsed = match parse_graph_value_text(current, value) {
            Ok(value) => value,
            Err(error) => {
                return (
                    self.report_graph_error("Graph property edit failed", error),
                    None,
                )
            }
        };
        self.set_graph_node_property(node, property, Some(parsed))
    }

    /// Commit a single component of a multi-component property (vector/color/rect)
    /// from a control's text. The current `GraphValue` supplies the other
    /// components unchanged; only `component` is replaced with the parsed number,
    /// and the whole updated value commits through the same `SetNodeProperty`
    /// transaction as `set_graph_node_property_by_text` (so undo reverts the whole
    /// set from the file-level journal). Bad node/property, an out-of-range
    /// component, a scalar property, or unparseable text fail exactly as the
    /// whole-value by-text setter fails.
    pub fn set_graph_node_property_component_by_text(
        &mut self,
        node: &str,
        property: &str,
        component: usize,
        value: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let node = match node.parse::<NodeId>() {
            Ok(node) => node,
            Err(_) => {
                return (
                    self.report_graph_error(
                        "Graph property edit failed",
                        GraphAuthoringError::InvalidElementId(node.to_string()),
                    ),
                    None,
                )
            }
        };
        let property = match DescriptorKey::new(property) {
            Ok(property) => property,
            Err(error) => {
                return (
                    self.report_graph_error(
                        "Graph property edit failed",
                        GraphAuthoringError::InvalidEdit(error.to_string()),
                    ),
                    None,
                )
            }
        };
        let Some(session) = self.graph_session.as_ref() else {
            return (
                self.report_graph_error(
                    "Graph property edit failed",
                    GraphAuthoringError::NoOpenGraph,
                ),
                None,
            );
        };
        let Some(node_model) = session.source().graph().node(node) else {
            return (
                self.report_graph_error(
                    "Graph property edit failed",
                    GraphAuthoringError::InvalidElementId(node.to_string()),
                ),
                None,
            );
        };
        let Some(current) = node_model.properties.get(&property) else {
            return (
                self.report_graph_error(
                    "Graph property edit failed",
                    GraphAuthoringError::InvalidEdit(format!(
                        "node {node} has no authored property '{property}'"
                    )),
                ),
                None,
            );
        };
        let parsed = match parse_graph_value_component_text(current, component, value) {
            Ok(value) => value,
            Err(error) => {
                return (
                    self.report_graph_error("Graph property edit failed", error),
                    None,
                )
            }
        };
        self.set_graph_node_property(node, property, Some(parsed))
    }

    pub fn connect_graph_edge(
        &mut self,
        edge: GraphEdge,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        self.apply_graph_commands("Connect Graph edge", vec![GraphCommand::Connect { edge }])
    }

    pub fn set_graph_viewport(&mut self, pan: [f32; 2], zoom: f32) -> EditorCommandResult {
        if !pan.into_iter().all(f32::is_finite) || !zoom.is_finite() || zoom <= 0.0 {
            return self.report_graph_error(
                "Graph viewport update failed",
                GraphAuthoringError::InvalidEdit(
                    "viewport pan and zoom must be finite, and zoom must be positive".to_string(),
                ),
            );
        }
        let Some(session) = self.graph_session.as_mut() else {
            return self.report_graph_error(
                "Graph viewport update failed",
                GraphAuthoringError::NoOpenGraph,
            );
        };
        session.view_mut().set_viewport(pan, zoom);
        EditorCommandResult::succeeded(
            "Graph viewport updated.",
            "graph",
            vec![EditorRefreshHint::Assets],
        )
    }

    pub fn select_graph_element(
        &mut self,
        element: Option<GraphElementId>,
        additive: bool,
    ) -> EditorCommandResult {
        let Some(session) = self.graph_session.as_mut() else {
            return self
                .report_graph_error("Graph selection failed", GraphAuthoringError::NoOpenGraph);
        };
        if let Some(element) = element {
            if !session.contains_element(element) {
                return self.report_graph_error(
                    "Graph selection failed",
                    GraphAuthoringError::InvalidElementId(element.uuid().to_string()),
                );
            }
        }
        session.view_mut().set_selection(element, additive);
        EditorCommandResult::succeeded(
            "Graph selection updated.",
            "graph",
            vec![EditorRefreshHint::Inspector, EditorRefreshHint::Assets],
        )
    }

    /// String adapter for shell/host surfaces. Stable IDs remain typed as soon
    /// as they cross the service boundary.
    pub fn select_graph_element_by_id(
        &mut self,
        kind: &str,
        id: &str,
        additive: bool,
    ) -> EditorCommandResult {
        let element = if id.is_empty() {
            None
        } else {
            match parse_element_id(kind, id) {
                Ok(element) => Some(element),
                Err(error) => return self.report_graph_error("Graph selection failed", error),
            }
        };
        self.select_graph_element(element, additive)
    }

    /// Set-based selection for marquee and multi-select gestures: replace the
    /// selection with `elements` (or union them in when `additive`). Validated
    /// and routed through the same view-state path as the single-element select
    /// so the primary/selection invariants stay identical. An unknown element
    /// rejects the whole set, exactly as `select_graph_element` rejects one.
    pub fn select_graph_elements(
        &mut self,
        elements: Vec<GraphElementId>,
        additive: bool,
    ) -> EditorCommandResult {
        let Some(session) = self.graph_session.as_ref() else {
            return self
                .report_graph_error("Graph selection failed", GraphAuthoringError::NoOpenGraph);
        };
        if let Some(invalid) = elements
            .iter()
            .find(|element| !session.contains_element(**element))
        {
            let invalid = invalid.uuid().to_string();
            return self.report_graph_error(
                "Graph selection failed",
                GraphAuthoringError::InvalidElementId(invalid),
            );
        }
        // Re-borrow mutably now that every element is known-valid; the immutable
        // borrow above ends here.
        self.graph_session
            .as_mut()
            .expect("graph session present")
            .view_mut()
            .set_selection_many(elements, additive);
        EditorCommandResult::succeeded(
            "Graph selection updated.",
            "graph",
            vec![EditorRefreshHint::Inspector, EditorRefreshHint::Assets],
        )
    }

    pub fn delete_selected_graph_elements(
        &mut self,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let Some(session) = self.graph_session.as_ref() else {
            return (
                self.report_graph_error("Graph delete failed", GraphAuthoringError::NoOpenGraph),
                None,
            );
        };
        let elements = session
            .snapshot()
            .view
            .selection
            .into_iter()
            .collect::<Vec<_>>();
        if elements.is_empty() {
            return (
                EditorCommandResult::no_op(
                    "No Graph elements are selected.",
                    "graph",
                    GRAPH_REFRESH_HINTS.to_vec(),
                ),
                None,
            );
        }
        self.delete_graph_elements(elements)
    }

    /// Copy the current Graph selection into the editor-internal clipboard.
    ///
    /// Pure capture: no document mutation and no transaction, so copy never
    /// touches undo history. The selection is snapshotted into a domain-agnostic
    /// [`GraphFragment`](acacia_graph::GraphFragment) -- nodes/variables/groups/
    /// notes plus only the edges whose both endpoints are selected. An empty
    /// selection, or one naming only ports/edges (which carry nothing on their
    /// own), is a clean no-op that leaves any previously copied fragment intact.
    pub fn copy_graph_selection(&mut self) -> EditorCommandResult {
        let Some(session) = self.graph_session.as_ref() else {
            return self.report_graph_error("Graph copy failed", GraphAuthoringError::NoOpenGraph);
        };
        let snapshot = session.snapshot();
        let fragment = acacia_graph::GraphFragment::from_selection(
            &snapshot.document,
            snapshot.view.selection.iter().copied(),
        );
        if fragment_is_empty(&fragment) {
            return EditorCommandResult::no_op(
                "No Graph elements are selected to copy.",
                "graph",
                Vec::new(),
            );
        }
        let count = fragment.nodes.len()
            + fragment.variables.len()
            + fragment.groups.len()
            + fragment.notes.len();
        self.graph_clipboard = Some(fragment);
        EditorCommandResult::succeeded(
            format!("Copied {count} Graph element(s)."),
            "graph",
            Vec::new(),
        )
    }

    /// Whether the editor-internal Graph clipboard currently holds a fragment.
    /// Pure query; drives the Paste command's enablement.
    pub fn has_graph_clipboard(&self) -> bool {
        self.graph_clipboard.is_some()
    }

    /// The authored bounding box `[min_x, min_y, max_x, max_y]` of the stored
    /// clipboard fragment, or `None` when the clipboard is empty (or holds no
    /// positioned geometry). The shell reads the min corner to translate a
    /// surface-space paste target into the [`PasteFragment`](GraphCommand::PasteFragment)
    /// offset so the fragment's top-left lands under the cursor.
    pub fn graph_clipboard_bounds(&self) -> Option<[f32; 4]> {
        self.graph_clipboard
            .as_ref()
            .and_then(graph_fragment_bounds)
    }

    /// Paste the stored clipboard fragment into the open Graph, offset by
    /// `offset` (authored units, applied verbatim). Commits as a single
    /// journaled transaction -- one undo step -- then replaces the selection with
    /// the freshly-pasted elements. A missing session, empty clipboard, or
    /// non-finite offset fails/no-ops cleanly without touching the document.
    pub fn paste_graph_clipboard(
        &mut self,
        offset: [f32; 2],
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let fragment = self.graph_clipboard.clone();
        self.paste_graph_fragment(
            fragment,
            offset,
            "Paste Graph selection",
            "The Graph clipboard is empty.",
        )
    }

    /// Duplicate the current Graph selection, offset by `offset` (the shell fixes
    /// this at `[40, 40]` so the copy sits visibly beside the original). Copy and
    /// paste in ONE undo step, built from a LOCAL fragment so the stored
    /// clipboard is left untouched -- a duplicate never overwrites what the user
    /// last copied. The freshly-created elements become the new selection.
    pub fn duplicate_graph_selection(
        &mut self,
        offset: [f32; 2],
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let Some(session) = self.graph_session.as_ref() else {
            return (
                self.report_graph_error("Graph duplicate failed", GraphAuthoringError::NoOpenGraph),
                None,
            );
        };
        let snapshot = session.snapshot();
        let fragment = acacia_graph::GraphFragment::from_selection(
            &snapshot.document,
            snapshot.view.selection.iter().copied(),
        );
        self.paste_graph_fragment(
            Some(fragment),
            offset,
            "Duplicate Graph selection",
            "No Graph elements are selected to duplicate.",
        )
    }

    /// Shared body for paste and duplicate: guard the offset and fragment, commit
    /// one `PasteFragment` transaction, then select the created elements. Ports
    /// are excluded from the post-paste selection -- they are node sub-elements,
    /// never independently selectable -- matching every other selection path.
    fn paste_graph_fragment(
        &mut self,
        fragment: Option<acacia_graph::GraphFragment>,
        offset: [f32; 2],
        label: &str,
        empty_message: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        if !offset[0].is_finite() || !offset[1].is_finite() {
            return (
                self.report_graph_error(
                    "Graph paste failed",
                    GraphAuthoringError::InvalidEdit(
                        "paste offset must contain finite values".to_string(),
                    ),
                ),
                None,
            );
        }
        let fragment = match fragment {
            Some(fragment) if !fragment_is_empty(&fragment) => fragment,
            _ => {
                return (
                    EditorCommandResult::no_op(
                        empty_message,
                        "graph",
                        GRAPH_REFRESH_HINTS.to_vec(),
                    ),
                    None,
                )
            }
        };
        let (result, outcome) = self.apply_graph_commands(
            label,
            vec![GraphCommand::PasteFragment { fragment, offset }],
        );
        if let Some(outcome) = &outcome {
            let pasted: Vec<GraphElementId> = outcome
                .created
                .iter()
                .copied()
                .filter(|element| !matches!(element, GraphElementId::Port(_)))
                .collect();
            if !pasted.is_empty() {
                let _ = self.select_graph_elements(pasted, false);
            }
        }
        (result, outcome)
    }

    pub fn create_graph_node(
        &mut self,
        kind: &str,
        x: f32,
        y: f32,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        if !x.is_finite() || !y.is_finite() {
            return (
                self.report_graph_error(
                    "Graph node create failed",
                    GraphAuthoringError::InvalidEdit(
                        "node position must contain finite values".to_string(),
                    ),
                ),
                None,
            );
        }
        let Some(session) = self.graph_session.as_ref() else {
            return (
                self.report_graph_error(
                    "Graph node create failed",
                    GraphAuthoringError::NoOpenGraph,
                ),
                None,
            );
        };
        let document = session.source().graph();
        let node = match node_for_domain(document.domain.key.as_str(), kind, [x, y]) {
            Ok(node) => node,
            Err(error) => {
                return (
                    self.report_graph_error("Graph node create failed", error),
                    None,
                )
            }
        };
        let created_id = node.id;
        let result = self.apply_graph_commands(
            format!("Create Graph node {kind}"),
            vec![GraphCommand::CreateNode { node }],
        );
        if result.0.is_success() {
            let _ = self.select_graph_element(Some(GraphElementId::Node(created_id)), false);
        }
        result
    }

    pub fn move_graph_node(
        &mut self,
        id: &str,
        x: f32,
        y: f32,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let node = match id.parse::<NodeId>() {
            Ok(node) => node,
            Err(_) => {
                return (
                    self.report_graph_error(
                        "Graph node move failed",
                        GraphAuthoringError::InvalidElementId(id.to_string()),
                    ),
                    None,
                )
            }
        };
        if !x.is_finite() || !y.is_finite() {
            return (
                self.report_graph_error(
                    "Graph node move failed",
                    GraphAuthoringError::InvalidEdit(
                        "node position must contain finite values".to_string(),
                    ),
                ),
                None,
            );
        }
        self.move_graph_nodes(
            format!("Move Graph node {node}"),
            BTreeMap::from([(node, [x, y])]),
        )
    }

    pub fn connect_graph_ports(
        &mut self,
        from: &str,
        to: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let from = match from.parse::<PortId>() {
            Ok(port) => port,
            Err(_) => {
                return (
                    self.report_graph_error(
                        "Graph connection failed",
                        GraphAuthoringError::InvalidElementId(from.to_string()),
                    ),
                    None,
                )
            }
        };
        let to = match to.parse::<PortId>() {
            Ok(port) => port,
            Err(_) => {
                return (
                    self.report_graph_error(
                        "Graph connection failed",
                        GraphAuthoringError::InvalidElementId(to.to_string()),
                    ),
                    None,
                )
            }
        };
        let Some(session) = self.graph_session.as_ref() else {
            return (
                self.report_graph_error(
                    "Graph connection failed",
                    GraphAuthoringError::NoOpenGraph,
                ),
                None,
            );
        };
        let graph = session.source().graph();
        let Some((from_node, from_port)) = graph.port(from) else {
            return (
                self.report_graph_error(
                    "Graph connection failed",
                    GraphAuthoringError::InvalidElementId(from.to_string()),
                ),
                None,
            );
        };
        let Some((to_node, to_port)) = graph.port(to) else {
            return (
                self.report_graph_error(
                    "Graph connection failed",
                    GraphAuthoringError::InvalidElementId(to.to_string()),
                ),
                None,
            );
        };
        let (output_node, output_port, input_node, input_port) =
            match (from_port.direction, to_port.direction) {
                (PortDirection::Output, PortDirection::Input) => {
                    (from_node.id, from_port, to_node.id, to_port)
                }
                (PortDirection::Input, PortDirection::Output) => {
                    (to_node.id, to_port, from_node.id, from_port)
                }
                _ => {
                    return (
                        self.report_graph_error(
                            "Graph connection failed",
                            GraphAuthoringError::InvalidEdit(
                                "a connection requires one input and one output port".to_string(),
                            ),
                        ),
                        None,
                    )
                }
            };
        if output_port.data_type != input_port.data_type {
            return (
                self.report_graph_error(
                    "Graph connection failed",
                    GraphAuthoringError::InvalidEdit(format!(
                        "port types '{}' and '{}' are not compatible",
                        output_port.data_type.key, input_port.data_type.key
                    )),
                ),
                None,
            );
        }
        let edge_kind = graph
            .edges
            .first()
            .map(|edge| edge.kind.clone())
            .unwrap_or_else(|| {
                let key = if graph.domain.key.as_str() == "acacia.shader" {
                    "acacia.shader.edge.value".to_string()
                } else {
                    format!("{}.edge.value", graph.domain.key)
                };
                descriptor(&key).expect("derived Graph edge descriptor is valid")
            });
        let edge = GraphEdge {
            id: EdgeId::new(),
            kind: edge_kind,
            from: GraphEndpoint {
                node: output_node,
                port: Some(output_port.id),
            },
            to: GraphEndpoint {
                node: input_node,
                port: Some(input_port.id),
            },
            order: None,
            properties: Default::default(),
            extensions: Default::default(),
        };
        let command = if input_port.capacity == PortCapacity::Single {
            GraphCommand::ReplaceConnection { edge }
        } else {
            GraphCommand::Connect { edge }
        };
        self.apply_graph_commands("Connect Graph ports", vec![command])
    }

    pub fn disconnect_graph_edge(
        &mut self,
        id: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let edge = match id.parse::<EdgeId>() {
            Ok(edge) => edge,
            Err(_) => {
                return (
                    self.report_graph_error(
                        "Graph disconnect failed",
                        GraphAuthoringError::InvalidElementId(id.to_string()),
                    ),
                    None,
                )
            }
        };
        self.apply_graph_commands(
            "Disconnect Graph edge",
            vec![GraphCommand::Disconnect { edge }],
        )
    }

    /// Disconnect every edge incident to any port of `node_id` in one
    /// transaction, so a single undo restores the whole fan. Edges that do not
    /// touch the node are left alone; disconnecting a node with no edges is a
    /// no-op rather than an error.
    pub fn disconnect_graph_node_edges(
        &mut self,
        node_id: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let node = match node_id.parse::<NodeId>() {
            Ok(node) => node,
            Err(_) => {
                return (
                    self.report_graph_error(
                        "Graph disconnect failed",
                        GraphAuthoringError::InvalidElementId(node_id.to_string()),
                    ),
                    None,
                )
            }
        };
        let Some(session) = self.graph_session.as_ref() else {
            return (
                self.report_graph_error(
                    "Graph disconnect failed",
                    GraphAuthoringError::NoOpenGraph,
                ),
                None,
            );
        };
        let graph = session.source().graph();
        if graph.node(node).is_none() {
            return (
                self.report_graph_error(
                    "Graph disconnect failed",
                    GraphAuthoringError::InvalidElementId(node.to_string()),
                ),
                None,
            );
        }
        let commands: Vec<GraphCommand> = graph
            .edges
            .iter()
            .filter(|edge| edge.from.node == node || edge.to.node == node)
            .map(|edge| GraphCommand::Disconnect { edge: edge.id })
            .collect();
        if commands.is_empty() {
            return (
                EditorCommandResult::no_op(
                    "No edges are connected to the node.",
                    "graph",
                    GRAPH_REFRESH_HINTS.to_vec(),
                ),
                None,
            );
        }
        self.apply_graph_commands("Disconnect Graph node edges", commands)
    }

    /// Disconnect every edge incident to `port_id` in one transaction, so a
    /// single undo restores them all. Edges on other ports are left alone;
    /// disconnecting a port with no edges is a no-op rather than an error.
    pub fn disconnect_graph_port_edges(
        &mut self,
        port_id: &str,
    ) -> (EditorCommandResult, Option<GraphEditOutcome>) {
        let port = match port_id.parse::<PortId>() {
            Ok(port) => port,
            Err(_) => {
                return (
                    self.report_graph_error(
                        "Graph disconnect failed",
                        GraphAuthoringError::InvalidElementId(port_id.to_string()),
                    ),
                    None,
                )
            }
        };
        let Some(session) = self.graph_session.as_ref() else {
            return (
                self.report_graph_error(
                    "Graph disconnect failed",
                    GraphAuthoringError::NoOpenGraph,
                ),
                None,
            );
        };
        let graph = session.source().graph();
        if graph.port(port).is_none() {
            return (
                self.report_graph_error(
                    "Graph disconnect failed",
                    GraphAuthoringError::InvalidElementId(port.to_string()),
                ),
                None,
            );
        }
        let commands: Vec<GraphCommand> = graph
            .edges
            .iter()
            .filter(|edge| edge.from.port == Some(port) || edge.to.port == Some(port))
            .map(|edge| GraphCommand::Disconnect { edge: edge.id })
            .collect();
        if commands.is_empty() {
            return (
                EditorCommandResult::no_op(
                    "No edges are connected to the port.",
                    "graph",
                    GRAPH_REFRESH_HINTS.to_vec(),
                ),
                None,
            );
        }
        self.apply_graph_commands("Disconnect Graph port edges", commands)
    }

    pub fn frame_graph_selection(&mut self) -> EditorCommandResult {
        self.frame_graph_selection_in_viewport([1000.0, 700.0], [0.0, 0.0])
    }

    /// Frame the current selection in the concrete projection surface used by
    /// an editor host. `projection_origin` converts authored graph coordinates
    /// into the HTML surface coordinate system; both values are transient view
    /// facts and never enter Graph source or undo history.
    pub fn frame_graph_selection_in_viewport(
        &mut self,
        viewport_size: [f32; 2],
        projection_origin: [f32; 2],
    ) -> EditorCommandResult {
        if !viewport_size.into_iter().all(f32::is_finite)
            || !projection_origin.into_iter().all(f32::is_finite)
            || viewport_size.into_iter().any(|extent| extent <= 0.0)
        {
            return self.report_graph_error(
                "Frame Graph selection failed",
                GraphAuthoringError::InvalidEdit(
                    "frame viewport size must be positive and all frame coordinates must be finite"
                        .to_string(),
                ),
            );
        }
        let Some(session) = self.graph_session.as_mut() else {
            return self.report_graph_error(
                "Frame Graph selection failed",
                GraphAuthoringError::NoOpenGraph,
            );
        };
        let snapshot = session.snapshot();
        let bounds = graph_selection_bounds(&snapshot.document, &snapshot.view.selection);
        let Some([min_x, min_y, max_x, max_y]) = bounds else {
            return EditorCommandResult::no_op(
                "The Graph has no frameable elements.",
                "graph",
                vec![EditorRefreshHint::Assets],
            );
        };
        let width = (max_x - min_x).max(1.0);
        let height = (max_y - min_y).max(1.0);
        let padding = 48.0_f32.min(viewport_size[0].min(viewport_size[1]) * 0.2);
        let available_width = (viewport_size[0] - padding * 2.0).max(1.0);
        let available_height = (viewport_size[1] - padding * 2.0).max(1.0);
        let zoom = (available_width / width)
            .min(available_height / height)
            .clamp(0.2, 4.0);
        let center = [
            (min_x + max_x) * 0.5 + projection_origin[0],
            (min_y + max_y) * 0.5 + projection_origin[1],
        ];
        let pan = [
            viewport_size[0] * 0.5 - center[0] * zoom,
            viewport_size[1] * 0.5 - center[1] * zoom,
        ];
        session.view_mut().set_viewport(pan, zoom);
        EditorCommandResult::succeeded(
            "Framed Graph selection.",
            "graph",
            vec![EditorRefreshHint::Assets],
        )
    }

    #[cfg(feature = "editor-package-acacia-render")]
    pub fn create_shader_graph(&mut self, name: &str) -> (EditorCommandResult, Option<String>) {
        match project::create_shader_graph_asset(&mut self.state, name) {
            Ok((path, asset_id)) => {
                let asset_id = asset_id.to_string();
                self.state.select_asset(&asset_id);
                match self.open_graph_session(&asset_id, false) {
                    Ok(()) => (
                        EditorCommandResult::succeeded(
                            format!("Created Shader Graph asset {path}."),
                            "graph",
                            GRAPH_REFRESH_HINTS.to_vec(),
                        ),
                        Some(asset_id),
                    ),
                    Err(error) => (
                        self.report_graph_error("Open Shader Graph failed", error),
                        None,
                    ),
                }
            }
            Err(error) => (
                self.report_graph_error("Shader Graph create failed", error),
                None,
            ),
        }
    }

    pub(super) fn sync_graph_for_selected_asset(
        &mut self,
        asset_id: &str,
    ) -> Result<bool, GraphAuthoringError> {
        let is_graph = self.state.assets().iter().any(|asset| {
            asset.id == asset_id
                && asset.data_type_name.as_deref() == Some(acacia_graph::GRAPH_SOURCE_TYPE)
        });
        if !is_graph {
            self.graph_session = None;
            return Ok(false);
        }
        self.open_graph_session(asset_id, true)?;
        Ok(true)
    }

    pub(super) fn clear_graph_session(&mut self) {
        self.graph_session = None;
    }

    /// Keep an open Graph aligned with registry refreshes, moves, renames, and
    /// deletes. Invalid externally edited bytes leave the previous snapshot in
    /// place and surface a warning; the next authored commit will still fail
    /// its exact-byte conflict check until the user explicitly reloads or fixes
    /// the source.
    pub(super) fn sync_graph_session_after_assets_changed(&mut self) {
        let selected = self.state.snapshot().selected_asset_id;
        if let Err(error) = self.sync_graph_for_selected_asset(&selected) {
            self.state.report_warn(
                format!("Graph session could not synchronize after asset refresh: {error}"),
                "graph",
            );
        }
    }

    pub(super) fn reload_graph_after_history_replay(
        &mut self,
        replay: Option<&EditorHistoryReplay>,
    ) {
        let Some(replay) = replay else {
            return;
        };
        let Some(session) = self.graph_session.as_ref() else {
            let selected = self.state.snapshot().selected_asset_id;
            let selected_id = selected.parse().ok();
            if selected_id.is_some_and(|id| replay.affected_asset_ids.contains(&id)) {
                if let Err(error) = self.sync_graph_for_selected_asset(&selected) {
                    self.state.report_warn(
                        format!("Graph session could not reopen after history replay: {error}"),
                        "graph",
                    );
                }
            }
            return;
        };
        let asset_id = session.asset_id();
        let source_path = session.source_path().to_path_buf();
        let affected = replay.affected_asset_ids.contains(&asset_id)
            || replay.affected_paths.contains(&source_path);
        if !affected {
            return;
        }
        if let Err(error) = self.open_graph_session(&asset_id.to_string(), true) {
            self.graph_session = None;
            self.state.report_warn(
                format!("Graph session closed after history replay: {error}"),
                "graph",
            );
        }
    }

    fn open_graph_session(
        &mut self,
        asset_id: &str,
        preserve_view: bool,
    ) -> Result<(), GraphAuthoringError> {
        let (id, source_path, source) = project::open_graph_asset_source(&self.state, asset_id)?;
        let import_state = self
            .state
            .assets()
            .iter()
            .find(|asset| asset.id == asset_id)
            .map(|asset| match asset.lifecycle_state {
                AssetLifecycleState::Imported => GraphImportState::Imported,
                AssetLifecycleState::Registered
                | AssetLifecycleState::ImportStale
                | AssetLifecycleState::SourceMissing => GraphImportState::NotAttempted,
            })
            .unwrap_or(GraphImportState::NotAttempted);
        let existing = self.graph_session.take();
        self.graph_session = Some(match existing {
            Some(mut session) if preserve_view && session.asset_id() == id => {
                let revision = session.revision().saturating_add(1);
                let import_state =
                    if session.source_hash() == acacia_asset::hash_bytes(source.source_bytes()) {
                        session.import_state().clone()
                    } else {
                        import_state
                    };
                session.replace_source(source_path, source, revision, import_state);
                session
            }
            _ => GraphEditorSession::new(id, source_path, source, import_state),
        });
        Ok(())
    }

    fn report_graph_error(
        &mut self,
        prefix: &str,
        error: GraphAuthoringError,
    ) -> EditorCommandResult {
        let kind = match &error {
            GraphAuthoringError::Project(error) => super::project_error_kind(error),
            GraphAuthoringError::Io(_) => EditorCommandErrorKind::Io,
            GraphAuthoringError::NoOpenGraph => EditorCommandErrorKind::State,
            GraphAuthoringError::ExternalSourceChange(_)
            | GraphAuthoringError::NotGraphAsset(_) => EditorCommandErrorKind::Asset,
            GraphAuthoringError::Source(_)
            | GraphAuthoringError::SourceApply(_)
            | GraphAuthoringError::Transaction(_)
            | GraphAuthoringError::InvalidAssetId(_)
            | GraphAuthoringError::InvalidElementId(_)
            | GraphAuthoringError::InvalidEdit(_) => EditorCommandErrorKind::Validation,
        };
        let message = format!("{prefix}: {error}");
        self.state.report_error(&message, "graph");
        EditorCommandResult::failed(message, "graph", kind, GRAPH_REFRESH_HINTS.to_vec())
    }
}

#[cfg(feature = "editor-package-acacia-render")]
fn shader_graph_create_options() -> Vec<GraphNodeCreateOption> {
    [
        ("constant-float", "Float", "Constants"),
        ("constant-vec2", "Vector 2", "Constants"),
        ("constant-vec3", "Vector 3", "Constants"),
        ("constant-vec4", "Vector 4", "Constants"),
        ("constant-color", "Color", "Constants"),
        ("add", "Add", "Math"),
        ("subtract", "Subtract", "Math"),
        ("multiply", "Multiply", "Math"),
        ("divide", "Divide", "Math"),
        ("vertex-uv", "Vertex UV", "Input"),
        ("sample-texture-2d", "Sample Texture 2D", "Texture"),
        ("output-unlit", "Unlit Output", "Output"),
        ("output-pbr", "PBR Output", "Output"),
    ]
    .into_iter()
    .map(|(kind, label, category)| GraphNodeCreateOption::new(kind, label, category))
    .collect()
}

#[cfg(not(feature = "editor-package-acacia-render"))]
fn shader_graph_create_options() -> Vec<GraphNodeCreateOption> {
    Vec::new()
}

fn descriptor_display_label(key: &str) -> String {
    let tail = key.rsplit('.').next().unwrap_or(key);
    let mut label = String::new();
    for (index, word) in tail
        .split(['_', '-'])
        .filter(|word| !word.is_empty())
        .enumerate()
    {
        if index > 0 {
            label.push(' ');
        }
        let mut characters = word.chars();
        if let Some(first) = characters.next() {
            label.extend(first.to_uppercase());
            label.extend(characters);
        }
    }
    if label.is_empty() {
        key.to_string()
    } else {
        label
    }
}

fn parse_element_id(kind: &str, id: &str) -> Result<GraphElementId, GraphAuthoringError> {
    let invalid = || GraphAuthoringError::InvalidElementId(format!("{kind}:{id}"));
    match kind.trim().to_ascii_lowercase().as_str() {
        "node" => id.parse().map(GraphElementId::Node).map_err(|_| invalid()),
        "port" => id.parse().map(GraphElementId::Port).map_err(|_| invalid()),
        "edge" | "wire" => id.parse().map(GraphElementId::Edge).map_err(|_| invalid()),
        "variable" => id
            .parse()
            .map(GraphElementId::Variable)
            .map_err(|_| invalid()),
        "group" => id.parse().map(GraphElementId::Group).map_err(|_| invalid()),
        "note" => id.parse().map(GraphElementId::Note).map_err(|_| invalid()),
        _ => Err(invalid()),
    }
}

fn parse_graph_value_text(
    current: &GraphValue,
    text: &str,
) -> Result<GraphValue, GraphAuthoringError> {
    let invalid = |expected: &str| {
        GraphAuthoringError::InvalidEdit(format!("'{text}' is not a valid {expected}"))
    };
    let parsed = match current {
        GraphValue::Bool(_) => GraphValue::Bool(match text.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "on" | "yes" => true,
            "false" | "0" | "off" | "no" => false,
            _ => return Err(invalid("boolean")),
        }),
        GraphValue::I64(_) => GraphValue::I64(text.trim().parse().map_err(|_| invalid("i64"))?),
        GraphValue::U64(_) => GraphValue::U64(text.trim().parse().map_err(|_| invalid("u64"))?),
        GraphValue::F64(_) => {
            GraphValue::F64(text.trim().parse().map_err(|_| invalid("finite number"))?)
        }
        GraphValue::String(_) => GraphValue::String(text.to_string()),
        GraphValue::Enum(_) => GraphValue::Enum(
            DescriptorKey::new(text.trim()).map_err(|_| invalid("descriptor key"))?,
        ),
        GraphValue::Flags(_) => GraphValue::Flags(
            text.split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(|item| DescriptorKey::new(item).map_err(|_| invalid("descriptor key list")))
                .collect::<Result<Vec<_>, _>>()?,
        ),
        GraphValue::Vec2(_) => GraphValue::Vec2(parse_number_array::<2>(text)?),
        GraphValue::Vec3(_) => GraphValue::Vec3(parse_number_array::<3>(text)?),
        GraphValue::Vec4(_) => GraphValue::Vec4(parse_number_array::<4>(text)?),
        GraphValue::Color(_) => GraphValue::Color(parse_number_array::<4>(text)?),
        GraphValue::Rect(_) => GraphValue::Rect(parse_number_array::<4>(text)?),
        GraphValue::Asset(asset) => GraphValue::Asset(acacia_graph::GraphAssetValue {
            asset: text.trim().parse().map_err(|_| invalid("asset UUID"))?,
            expected: asset.expected.clone(),
        }),
        GraphValue::Graph(_) => {
            GraphValue::Graph(text.trim().parse().map_err(|_| invalid("Graph UUID"))?)
        }
        GraphValue::Node(_) => {
            GraphValue::Node(text.trim().parse().map_err(|_| invalid("node UUID"))?)
        }
        GraphValue::Variable(_) => {
            GraphValue::Variable(text.trim().parse().map_err(|_| invalid("variable UUID"))?)
        }
        GraphValue::Opaque(_) => {
            let table = toml::from_str::<toml::Table>(&format!("value = {text}"))
                .map_err(|_| invalid("TOML value"))?;
            GraphValue::Opaque(
                table
                    .get("value")
                    .cloned()
                    .ok_or_else(|| invalid("TOML value"))?,
            )
        }
        GraphValue::List(_) | GraphValue::Map(_) => {
            return Err(GraphAuthoringError::InvalidEdit(
                "list and map properties require a structured Graph editor control".to_string(),
            ))
        }
    };
    if !parsed.is_finite() {
        return Err(invalid("finite value"));
    }
    Ok(parsed)
}

/// Parse `text` as a single finite number and splice it into `component` of a
/// multi-component `current` value, leaving the other components untouched. The
/// number is parsed exactly like one token of `parse_number_array` (trimmed,
/// `f64`). Scalar/string/bool properties (no editable components) and an
/// out-of-range component index both fail with an `InvalidEdit`.
fn parse_graph_value_component_text(
    current: &GraphValue,
    component: usize,
    text: &str,
) -> Result<GraphValue, GraphAuthoringError> {
    let parsed = text.trim().parse::<f64>().map_err(|_| {
        GraphAuthoringError::InvalidEdit(format!("'{text}' is not a valid finite number"))
    })?;
    let updated = match current {
        GraphValue::Vec2(value) => GraphValue::Vec2(replace_component(value, component, parsed)?),
        GraphValue::Vec3(value) => GraphValue::Vec3(replace_component(value, component, parsed)?),
        GraphValue::Vec4(value) => GraphValue::Vec4(replace_component(value, component, parsed)?),
        GraphValue::Color(value) => GraphValue::Color(replace_component(value, component, parsed)?),
        GraphValue::Rect(value) => GraphValue::Rect(replace_component(value, component, parsed)?),
        _ => {
            return Err(GraphAuthoringError::InvalidEdit(
                "property has no editable components".to_string(),
            ))
        }
    };
    if !updated.is_finite() {
        return Err(GraphAuthoringError::InvalidEdit(format!(
            "'{text}' is not a valid finite value"
        )));
    }
    Ok(updated)
}

fn replace_component<const N: usize>(
    current: &[f64; N],
    component: usize,
    value: f64,
) -> Result<[f64; N], GraphAuthoringError> {
    if component >= N {
        return Err(GraphAuthoringError::InvalidEdit(format!(
            "component index {component} is out of range for a {N}-component value"
        )));
    }
    let mut updated = *current;
    updated[component] = value;
    Ok(updated)
}

fn parse_number_array<const N: usize>(text: &str) -> Result<[f64; N], GraphAuthoringError> {
    let trimmed = text.trim().trim_start_matches('[').trim_end_matches(']');
    let values = trimmed
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(|item| item.parse::<f64>())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| {
            GraphAuthoringError::InvalidEdit(format!(
                "'{text}' is not a comma-separated {N}-component number"
            ))
        })?;
    values.try_into().map_err(|values: Vec<f64>| {
        GraphAuthoringError::InvalidEdit(format!(
            "'{text}' has {} components; expected {N}",
            values.len()
        ))
    })
}

fn node_for_domain(
    domain: &str,
    kind: &str,
    position: [f32; 2],
) -> Result<GraphNode, GraphAuthoringError> {
    if kind.trim().is_empty() {
        return Err(GraphAuthoringError::InvalidEdit(
            "node kind cannot be empty".to_string(),
        ));
    }
    if domain == "acacia.shader" {
        #[cfg(feature = "editor-package-acacia-render")]
        return shader_graph_node(kind, position);
        #[cfg(not(feature = "editor-package-acacia-render"))]
        return Err(GraphAuthoringError::InvalidEdit(
            "Shader Graph node creation requires the acacia-render package".to_string(),
        ));
    }
    let kind = descriptor(kind).map_err(|error| {
        GraphAuthoringError::InvalidEdit(format!(
            "'{kind}' is not a valid node descriptor key: {error}"
        ))
    })?;
    Ok(GraphNode {
        id: NodeId::new(),
        kind,
        kind_version: 1,
        position,
        authored_size: None,
        parent: None,
        properties: Default::default(),
        ports: Vec::new(),
        extensions: Default::default(),
    })
}

#[cfg(feature = "editor-package-acacia-render")]
fn shader_graph_node(
    requested_kind: &str,
    position: [f32; 2],
) -> Result<GraphNode, GraphAuthoringError> {
    use acacia_shader::ShaderGraphDescriptorKeys as Keys;

    let kind = match requested_kind {
        "constant-float" | Keys::NODE_CONSTANT_FLOAT => Keys::NODE_CONSTANT_FLOAT,
        "constant-vec2" | Keys::NODE_CONSTANT_VEC2 => Keys::NODE_CONSTANT_VEC2,
        "constant-vec3" | Keys::NODE_CONSTANT_VEC3 => Keys::NODE_CONSTANT_VEC3,
        "constant-vec4" | Keys::NODE_CONSTANT_VEC4 => Keys::NODE_CONSTANT_VEC4,
        "constant-color" | Keys::NODE_CONSTANT_COLOR => Keys::NODE_CONSTANT_COLOR,
        "add" | Keys::NODE_ADD => Keys::NODE_ADD,
        "subtract" | Keys::NODE_SUBTRACT => Keys::NODE_SUBTRACT,
        "multiply" | Keys::NODE_MULTIPLY => Keys::NODE_MULTIPLY,
        "divide" | Keys::NODE_DIVIDE => Keys::NODE_DIVIDE,
        "vertex-uv" | Keys::NODE_VERTEX_UV => Keys::NODE_VERTEX_UV,
        "sample-texture-2d" | Keys::NODE_SAMPLE_TEXTURE_2D => Keys::NODE_SAMPLE_TEXTURE_2D,
        "output-unlit" | Keys::NODE_OUTPUT_UNLIT => Keys::NODE_OUTPUT_UNLIT,
        "output-pbr" | Keys::NODE_OUTPUT_PBR => Keys::NODE_OUTPUT_PBR,
        "parameter" | Keys::NODE_PARAMETER => {
            return Err(GraphAuthoringError::InvalidEdit(
                "create a parameter variable before creating its parameter node".to_string(),
            ))
        }
        _ => {
            return Err(GraphAuthoringError::InvalidEdit(format!(
                "unsupported Shader Graph node kind '{requested_kind}'"
            )))
        }
    };

    let mut node = GraphNode {
        id: NodeId::new(),
        kind: graph_descriptor(kind),
        kind_version: 1,
        position,
        authored_size: None,
        parent: None,
        properties: Default::default(),
        ports: Vec::new(),
        extensions: Default::default(),
    };
    let value_property = graph_descriptor(Keys::PROPERTY_VALUE).key;
    match kind {
        Keys::NODE_CONSTANT_FLOAT => {
            node.properties.insert(value_property, GraphValue::F64(0.0));
            node.ports.push(shader_port(
                Keys::PORT_CONSTANT_FLOAT_VALUE,
                PortDirection::Output,
                Keys::TYPE_FLOAT,
                0,
            ));
        }
        Keys::NODE_CONSTANT_VEC2 => {
            node.properties
                .insert(value_property, GraphValue::Vec2([0.0, 0.0]));
            node.ports.push(shader_port(
                Keys::PORT_CONSTANT_VEC2_VALUE,
                PortDirection::Output,
                Keys::TYPE_VEC2,
                0,
            ));
        }
        Keys::NODE_CONSTANT_VEC3 => {
            node.properties
                .insert(value_property, GraphValue::Vec3([0.0, 0.0, 0.0]));
            node.ports.push(shader_port(
                Keys::PORT_CONSTANT_VEC3_VALUE,
                PortDirection::Output,
                Keys::TYPE_VEC3,
                0,
            ));
        }
        Keys::NODE_CONSTANT_VEC4 => {
            node.properties
                .insert(value_property, GraphValue::Vec4([0.0, 0.0, 0.0, 0.0]));
            node.ports.push(shader_port(
                Keys::PORT_CONSTANT_VEC4_VALUE,
                PortDirection::Output,
                Keys::TYPE_VEC4,
                0,
            ));
        }
        Keys::NODE_CONSTANT_COLOR => {
            node.properties
                .insert(value_property, GraphValue::Color([1.0, 1.0, 1.0, 1.0]));
            node.ports.push(shader_port(
                Keys::PORT_CONSTANT_COLOR_VALUE,
                PortDirection::Output,
                Keys::TYPE_COLOR,
                0,
            ));
        }
        Keys::NODE_ADD | Keys::NODE_SUBTRACT | Keys::NODE_MULTIPLY | Keys::NODE_DIVIDE => {
            node.ports.extend([
                shader_port(
                    Keys::PORT_ARITHMETIC_A,
                    PortDirection::Input,
                    Keys::TYPE_FLOAT,
                    0,
                ),
                shader_port(
                    Keys::PORT_ARITHMETIC_B,
                    PortDirection::Input,
                    Keys::TYPE_FLOAT,
                    1,
                ),
                shader_port(
                    Keys::PORT_ARITHMETIC_RESULT,
                    PortDirection::Output,
                    Keys::TYPE_FLOAT,
                    2,
                ),
            ]);
        }
        Keys::NODE_VERTEX_UV => node.ports.push(shader_port(
            Keys::PORT_VERTEX_UV_VALUE,
            PortDirection::Output,
            Keys::TYPE_VEC2,
            0,
        )),
        Keys::NODE_SAMPLE_TEXTURE_2D => node.ports.extend([
            shader_port(
                Keys::PORT_SAMPLE_TEXTURE,
                PortDirection::Input,
                Keys::TYPE_TEXTURE_2D,
                0,
            ),
            shader_port(
                Keys::PORT_SAMPLE_UV,
                PortDirection::Input,
                Keys::TYPE_VEC2,
                1,
            ),
            shader_port(
                Keys::PORT_SAMPLE_COLOR,
                PortDirection::Output,
                Keys::TYPE_COLOR,
                2,
            ),
        ]),
        Keys::NODE_OUTPUT_UNLIT => node.ports.extend([
            shader_port(
                Keys::PORT_UNLIT_COLOR,
                PortDirection::Input,
                Keys::TYPE_COLOR,
                0,
            ),
            shader_port(
                Keys::PORT_UNLIT_ALPHA,
                PortDirection::Input,
                Keys::TYPE_FLOAT,
                1,
            ),
        ]),
        Keys::NODE_OUTPUT_PBR => node.ports.extend([
            shader_port(
                Keys::PORT_PBR_ALBEDO,
                PortDirection::Input,
                Keys::TYPE_COLOR,
                0,
            ),
            shader_port(
                Keys::PORT_PBR_NORMAL,
                PortDirection::Input,
                Keys::TYPE_VEC3,
                1,
            ),
            shader_port(
                Keys::PORT_PBR_METALLIC,
                PortDirection::Input,
                Keys::TYPE_FLOAT,
                2,
            ),
            shader_port(
                Keys::PORT_PBR_ROUGHNESS,
                PortDirection::Input,
                Keys::TYPE_FLOAT,
                3,
            ),
            shader_port(
                Keys::PORT_PBR_EMISSION,
                PortDirection::Input,
                Keys::TYPE_COLOR,
                4,
            ),
            shader_port(Keys::PORT_PBR_AO, PortDirection::Input, Keys::TYPE_FLOAT, 5),
            shader_port(
                Keys::PORT_PBR_ALPHA,
                PortDirection::Input,
                Keys::TYPE_FLOAT,
                6,
            ),
        ]),
        _ => unreachable!("Shader Graph node kind was matched above"),
    }
    Ok(node)
}

#[cfg(feature = "editor-package-acacia-render")]
fn shader_port(
    definition: &str,
    direction: PortDirection,
    data_type: &str,
    order: i32,
) -> GraphPort {
    GraphPort {
        id: PortId::new(),
        definition: graph_descriptor(definition),
        direction,
        data_type: graph_descriptor(data_type),
        capacity: match direction {
            PortDirection::Input => PortCapacity::Single,
            PortDirection::Output => PortCapacity::Multi,
        },
        default_value: None,
        order,
        extensions: Default::default(),
    }
}

#[cfg(feature = "editor-package-acacia-render")]
fn graph_descriptor(key: &str) -> acacia_graph::DescriptorRef {
    descriptor(key).expect("static Shader Graph descriptor is valid")
}

/// Whether a fragment carries no positioned/authorable content. Ports are not
/// counted -- they exist only embedded in nodes -- so a fragment with no nodes,
/// variables, groups, or notes has nothing to paste.
fn fragment_is_empty(fragment: &acacia_graph::GraphFragment) -> bool {
    fragment.nodes.is_empty()
        && fragment.variables.is_empty()
        && fragment.groups.is_empty()
        && fragment.notes.is_empty()
}

/// Authored bounding box `[min_x, min_y, max_x, max_y]` of a clipboard fragment,
/// spanning its nodes, groups, and notes (variables carry no canvas geometry).
/// Mirrors [`graph_selection_bounds`]'s rect maths so paste placement matches
/// selection framing. `None` when the fragment has no positioned geometry.
fn graph_fragment_bounds(fragment: &acacia_graph::GraphFragment) -> Option<[f32; 4]> {
    let mut bounds: Option<[f32; 4]> = None;
    let include = |bounds: &mut Option<[f32; 4]>, rect: [f32; 4]| {
        let [x, y, width, height] = rect;
        let candidate = [x, y, x + width.max(1.0), y + height.max(1.0)];
        *bounds = Some(match *bounds {
            Some(current) => [
                current[0].min(candidate[0]),
                current[1].min(candidate[1]),
                current[2].max(candidate[2]),
                current[3].max(candidate[3]),
            ],
            None => candidate,
        });
    };
    for node in &fragment.nodes {
        let size = node.authored_size.unwrap_or([220.0, 128.0]);
        include(
            &mut bounds,
            [node.position[0], node.position[1], size[0], size[1]],
        );
    }
    for group in &fragment.groups {
        include(&mut bounds, group.bounds);
    }
    for note in &fragment.notes {
        include(
            &mut bounds,
            [
                note.position[0],
                note.position[1],
                note.size[0],
                note.size[1],
            ],
        );
    }
    bounds
}

fn graph_selection_bounds(
    graph: &acacia_graph::GraphDocument,
    selection: &std::collections::BTreeSet<GraphElementId>,
) -> Option<[f32; 4]> {
    let mut bounds: Option<[f32; 4]> = None;
    let include = |bounds: &mut Option<[f32; 4]>, rect: [f32; 4]| {
        let [x, y, width, height] = rect;
        let candidate = [x, y, x + width.max(1.0), y + height.max(1.0)];
        *bounds = Some(match *bounds {
            Some(current) => [
                current[0].min(candidate[0]),
                current[1].min(candidate[1]),
                current[2].max(candidate[2]),
                current[3].max(candidate[3]),
            ],
            None => candidate,
        });
    };
    let node_rect = |node: &GraphNode| {
        let size = node.authored_size.unwrap_or([220.0, 128.0]);
        [node.position[0], node.position[1], size[0], size[1]]
    };

    if selection.is_empty() {
        for node in &graph.nodes {
            include(&mut bounds, node_rect(node));
        }
        for group in &graph.groups {
            include(&mut bounds, group.bounds);
        }
        for note in &graph.notes {
            include(
                &mut bounds,
                [
                    note.position[0],
                    note.position[1],
                    note.size[0],
                    note.size[1],
                ],
            );
        }
        return bounds;
    }

    for element in selection {
        match *element {
            GraphElementId::Node(id) => {
                if let Some(node) = graph.node(id) {
                    include(&mut bounds, node_rect(node));
                }
            }
            GraphElementId::Port(id) => {
                if let Some((node, _)) = graph.port(id) {
                    include(&mut bounds, node_rect(node));
                }
            }
            GraphElementId::Edge(id) => {
                if let Some(edge) = graph.edges.iter().find(|edge| edge.id == id) {
                    for node_id in [edge.from.node, edge.to.node] {
                        if let Some(node) = graph.node(node_id) {
                            include(&mut bounds, node_rect(node));
                        }
                    }
                }
            }
            GraphElementId::Group(id) => {
                if let Some(group) = graph.groups.iter().find(|group| group.id == id) {
                    include(&mut bounds, group.bounds);
                }
            }
            GraphElementId::Note(id) => {
                if let Some(note) = graph.notes.iter().find(|note| note.id == id) {
                    include(
                        &mut bounds,
                        [
                            note.position[0],
                            note.position[1],
                            note.size[0],
                            note.size[1],
                        ],
                    );
                }
            }
            GraphElementId::Variable(_) => {}
        }
    }
    bounds
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    use acacia_graph::{
        descriptor, EdgeId, GraphDocument, GraphEdge, GraphElementId, GraphEndpoint, GraphId,
        GraphNode, GraphPort, GraphSourceDocument, NodeId, PortCapacity, PortDirection, PortId,
    };

    use super::*;
    use crate::service::EditorCommandStatus;

    struct GraphFixture {
        _temp: tempfile::TempDir,
        service: EditorService,
        asset_id: String,
        source_file: PathBuf,
        node_id: NodeId,
        original_bytes: Vec<u8>,
    }

    fn graph_fixture() -> GraphFixture {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
        let source_file = project_dir.join("assets/graphs/test.acaciadata");
        std::fs::create_dir_all(source_file.parent().unwrap()).unwrap();

        let node_id = NodeId::new();
        let mut document =
            GraphDocument::new(GraphId::new(), descriptor("test.editor.graph").unwrap(), 1);
        let mut node = GraphNode {
            id: node_id,
            kind: descriptor("test.editor.node").unwrap(),
            kind_version: 1,
            position: [12.0, 24.0],
            authored_size: None,
            parent: None,
            properties: Default::default(),
            ports: Vec::new(),
            extensions: Default::default(),
        };
        node.properties.insert(
            descriptor("test.editor.property").unwrap().key,
            GraphValue::F64(0.25),
        );
        document.nodes.push(node);
        let canonical = GraphSourceDocument::from_graph(document).unwrap();
        let source = String::from_utf8(canonical.source_bytes().to_vec())
            .unwrap()
            .replacen(
                "type = \"Graph\"\n",
                "type = \"Graph\"\n# editor session sentinel: preserve exactly\n",
                1,
            );
        std::fs::write(&source_file, source.as_bytes()).unwrap();
        let original_bytes = std::fs::read(&source_file).unwrap();
        GraphSourceDocument::parse(&original_bytes).unwrap();

        let refreshed = service.refresh_assets();
        assert_eq!(refreshed.status, EditorCommandStatus::Succeeded);
        let asset_id = service
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/graphs/test.acaciadata")
            .unwrap()
            .id
            .clone();
        let selected = service.select_asset(&asset_id);
        assert_eq!(selected.status, EditorCommandStatus::Succeeded);
        assert!(service.graph_snapshot().is_some());

        GraphFixture {
            _temp: temp,
            service,
            asset_id,
            source_file,
            node_id,
            original_bytes,
        }
    }

    /// A fixture whose single node carries one property of every multi-component
    /// kind (plus a scalar), so the per-component setter can be exercised against
    /// each shape and against a value that has no components.
    fn graph_component_fixture() -> GraphFixture {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
        let source_file = project_dir.join("assets/graphs/components.acaciadata");
        std::fs::create_dir_all(source_file.parent().unwrap()).unwrap();

        let node_id = NodeId::new();
        let mut document =
            GraphDocument::new(GraphId::new(), descriptor("test.editor.graph").unwrap(), 1);
        let mut node = GraphNode {
            id: node_id,
            kind: descriptor("test.editor.node").unwrap(),
            kind_version: 1,
            position: [12.0, 24.0],
            authored_size: None,
            parent: None,
            properties: Default::default(),
            ports: Vec::new(),
            extensions: Default::default(),
        };
        for (key, value) in [
            ("test.editor.vec2", GraphValue::Vec2([1.0, 2.0])),
            ("test.editor.vec3", GraphValue::Vec3([1.0, 2.0, 3.0])),
            ("test.editor.vec4", GraphValue::Vec4([1.0, 2.0, 3.0, 4.0])),
            ("test.editor.color", GraphValue::Color([0.1, 0.2, 0.3, 0.4])),
            (
                "test.editor.rect",
                GraphValue::Rect([10.0, 20.0, 30.0, 40.0]),
            ),
            ("test.editor.scalar", GraphValue::F64(0.5)),
        ] {
            node.properties.insert(descriptor(key).unwrap().key, value);
        }
        document.nodes.push(node);
        let canonical = GraphSourceDocument::from_graph(document).unwrap();
        std::fs::write(&source_file, canonical.source_bytes()).unwrap();
        let original_bytes = std::fs::read(&source_file).unwrap();
        GraphSourceDocument::parse(&original_bytes).unwrap();

        let refreshed = service.refresh_assets();
        assert_eq!(refreshed.status, EditorCommandStatus::Succeeded);
        let asset_id = service
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/graphs/components.acaciadata")
            .unwrap()
            .id
            .clone();
        let selected = service.select_asset(&asset_id);
        assert_eq!(selected.status, EditorCommandStatus::Succeeded);
        assert!(service.graph_snapshot().is_some());

        GraphFixture {
            _temp: temp,
            service,
            asset_id,
            source_file,
            node_id,
            original_bytes,
        }
    }

    /// A fixture whose two nodes both author the same enum property with different
    /// variants (the primary also carries a scalar), so the option query can be
    /// exercised against the distinct-values collection, a non-enum property, and
    /// invalid ids.
    fn graph_enum_fixture() -> GraphFixture {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
        let source_file = project_dir.join("assets/graphs/enums.acaciadata");
        std::fs::create_dir_all(source_file.parent().unwrap()).unwrap();

        let node_id = NodeId::new();
        let mut document =
            GraphDocument::new(GraphId::new(), descriptor("test.editor.graph").unwrap(), 1);
        let mut primary = GraphNode {
            id: node_id,
            kind: descriptor("test.editor.node").unwrap(),
            kind_version: 1,
            position: [12.0, 24.0],
            authored_size: None,
            parent: None,
            properties: Default::default(),
            ports: Vec::new(),
            extensions: Default::default(),
        };
        primary.properties.insert(
            descriptor("test.editor.mode").unwrap().key,
            GraphValue::Enum(descriptor("test.editor.mode.linear").unwrap().key),
        );
        primary.properties.insert(
            descriptor("test.editor.scalar").unwrap().key,
            GraphValue::F64(0.5),
        );
        let mut secondary = GraphNode {
            id: NodeId::new(),
            kind: descriptor("test.editor.node").unwrap(),
            kind_version: 1,
            position: [220.0, 24.0],
            authored_size: None,
            parent: None,
            properties: Default::default(),
            ports: Vec::new(),
            extensions: Default::default(),
        };
        secondary.properties.insert(
            descriptor("test.editor.mode").unwrap().key,
            GraphValue::Enum(descriptor("test.editor.mode.nearest").unwrap().key),
        );
        document.nodes.push(primary);
        document.nodes.push(secondary);
        let canonical = GraphSourceDocument::from_graph(document).unwrap();
        std::fs::write(&source_file, canonical.source_bytes()).unwrap();
        let original_bytes = std::fs::read(&source_file).unwrap();
        GraphSourceDocument::parse(&original_bytes).unwrap();

        let refreshed = service.refresh_assets();
        assert_eq!(refreshed.status, EditorCommandStatus::Succeeded);
        let asset_id = service
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/graphs/enums.acaciadata")
            .unwrap()
            .id
            .clone();
        let selected = service.select_asset(&asset_id);
        assert_eq!(selected.status, EditorCommandStatus::Succeeded);
        assert!(service.graph_snapshot().is_some());

        GraphFixture {
            _temp: temp,
            service,
            asset_id,
            source_file,
            node_id,
            original_bytes,
        }
    }

    #[test]
    fn enum_property_options_collect_distinct_variants_with_current_selected() {
        let fixture = graph_enum_fixture();
        let options = fixture
            .service
            .graph_node_property_options(&fixture.node_id.to_string(), "test.editor.mode");
        // Both authored variants surface, sorted by descriptor key ("linear" < "nearest").
        let values: Vec<&str> = options.iter().map(|option| option.value.as_str()).collect();
        assert_eq!(
            values,
            vec!["test.editor.mode.linear", "test.editor.mode.nearest"]
        );
        // The label is the title-cased leaf segment (matching the create palette).
        assert_eq!(options[0].label, "Linear");
        assert_eq!(options[1].label, "Nearest");
        // The primary node's current value is the one flagged selected.
        assert!(options[0].selected);
        assert!(!options[1].selected);
    }

    #[test]
    fn non_enum_property_has_no_options() {
        let fixture = graph_enum_fixture();
        // A scalar property is not an enum, so the popover never opens.
        assert!(fixture
            .service
            .graph_node_property_options(&fixture.node_id.to_string(), "test.editor.scalar")
            .is_empty());
    }

    #[test]
    fn enum_options_reject_invalid_ids_without_error() {
        let fixture = graph_enum_fixture();
        let node = fixture.node_id.to_string();
        // An unparseable node id, an unknown-but-valid property, and a well-formed
        // but absent node all yield no options -- never a panic or an error.
        assert!(fixture
            .service
            .graph_node_property_options("not-a-node", "test.editor.mode")
            .is_empty());
        assert!(fixture
            .service
            .graph_node_property_options(&node, "test.editor.unknown")
            .is_empty());
        assert!(fixture
            .service
            .graph_node_property_options(&NodeId::new().to_string(), "test.editor.mode")
            .is_empty());
    }

    #[test]
    fn graph_frame_uses_projection_coordinates_without_authoring_a_change() {
        let mut fixture = graph_fixture();
        fixture
            .service
            .select_graph_element(Some(GraphElementId::Node(fixture.node_id)), false);
        let source_before = std::fs::read(&fixture.source_file).unwrap();
        let history_before = fixture.service.snapshot().undo_label;
        let viewport = [640.0, 360.0];
        let projection_origin = [228.0, 216.0];

        let result = fixture
            .service
            .frame_graph_selection_in_viewport(viewport, projection_origin);

        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        let snapshot = fixture.service.graph_snapshot().unwrap();
        let node = snapshot.document.node(fixture.node_id).unwrap();
        let size = node.authored_size.unwrap_or([220.0, 128.0]);
        let projected_center = [
            node.position[0] + size[0] * 0.5 + projection_origin[0],
            node.position[1] + size[1] * 0.5 + projection_origin[1],
        ];
        let screen_center = [
            snapshot.view.pan[0] + projected_center[0] * snapshot.view.zoom,
            snapshot.view.pan[1] + projected_center[1] * snapshot.view.zoom,
        ];
        assert!((screen_center[0] - viewport[0] * 0.5).abs() < 0.001);
        assert!((screen_center[1] - viewport[1] * 0.5).abs() < 0.001);
        assert_eq!(std::fs::read(&fixture.source_file).unwrap(), source_before);
        assert_eq!(fixture.service.snapshot().undo_label, history_before);
    }

    #[test]
    fn graph_edit_journals_exact_bytes_and_reloads_undo_redo_session() {
        let mut fixture = graph_fixture();
        fixture
            .service
            .select_graph_element(Some(GraphElementId::Node(fixture.node_id)), false);
        fixture.service.set_graph_viewport([80.0, -32.0], 1.5);

        let mut positions = BTreeMap::new();
        positions.insert(fixture.node_id, [300.0, 140.0]);
        let (result, outcome) = fixture
            .service
            .move_graph_nodes("Move test Graph node", positions);

        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        let outcome = outcome.unwrap();
        assert!(matches!(outcome.import_state, GraphImportState::Failed(_)));
        let edited_bytes = std::fs::read(&fixture.source_file).unwrap();
        assert_ne!(edited_bytes, fixture.original_bytes);
        assert!(String::from_utf8_lossy(&edited_bytes)
            .contains("# editor session sentinel: preserve exactly"));
        let edited = fixture.service.graph_snapshot().unwrap();
        assert_eq!(
            edited.document.node(fixture.node_id).unwrap().position,
            [300.0, 140.0]
        );
        assert_eq!(edited.view.pan, [80.0, -32.0]);
        assert_eq!(edited.view.zoom, 1.5);
        assert!(edited
            .view
            .selection
            .contains(&GraphElementId::Node(fixture.node_id)));

        let undone = fixture.service.undo();
        assert_eq!(undone.status, EditorCommandStatus::Succeeded);
        let replay = undone.history_replay.unwrap();
        assert_eq!(replay.transaction_id, outcome.transaction_id);
        assert_eq!(
            replay.affected_asset_ids,
            vec![fixture.asset_id.parse().unwrap()]
        );
        assert!(replay.affected_paths.contains(&fixture.source_file));
        assert_eq!(
            std::fs::read(&fixture.source_file).unwrap(),
            fixture.original_bytes
        );
        let restored = fixture.service.graph_snapshot().unwrap();
        assert_eq!(
            restored.document.node(fixture.node_id).unwrap().position,
            [12.0, 24.0]
        );
        assert_eq!(restored.view.pan, [80.0, -32.0]);
        assert!(restored
            .view
            .selection
            .contains(&GraphElementId::Node(fixture.node_id)));

        let redone = fixture.service.redo();
        assert_eq!(redone.status, EditorCommandStatus::Succeeded);
        assert_eq!(
            redone.history_replay.unwrap().transaction_id,
            outcome.transaction_id
        );
        assert_eq!(std::fs::read(&fixture.source_file).unwrap(), edited_bytes);
        assert_eq!(
            fixture
                .service
                .graph_snapshot()
                .unwrap()
                .document
                .node(fixture.node_id)
                .unwrap()
                .position,
            [300.0, 140.0]
        );
    }

    #[test]
    fn graph_edit_detects_external_source_change_and_reload_preserves_view() {
        let mut fixture = graph_fixture();
        fixture
            .service
            .select_graph_element(Some(GraphElementId::Node(fixture.node_id)), false);
        fixture.service.set_graph_viewport([16.0, 48.0], 0.75);
        let old_snapshot = fixture.service.graph_snapshot().unwrap();

        let mut externally_changed = fixture.original_bytes.clone();
        externally_changed.extend_from_slice(b"\n# changed outside the Graph editor\n");
        std::fs::write(&fixture.source_file, &externally_changed).unwrap();

        let mut positions = BTreeMap::new();
        positions.insert(fixture.node_id, [999.0, 999.0]);
        let (result, outcome) = fixture
            .service
            .move_graph_nodes("Move after conflict", positions);
        assert_eq!(result.status, EditorCommandStatus::Failed);
        assert_eq!(result.error_kind, Some(EditorCommandErrorKind::Asset));
        assert!(result
            .message
            .contains("changed outside this editor session"));
        assert!(outcome.is_none());
        assert_eq!(
            std::fs::read(&fixture.source_file).unwrap(),
            externally_changed
        );
        assert_eq!(
            fixture.service.graph_snapshot().unwrap().source_hash,
            old_snapshot.source_hash
        );

        let reloaded = fixture.service.reload_graph_asset();
        assert_eq!(reloaded.status, EditorCommandStatus::Succeeded);
        let snapshot = fixture.service.graph_snapshot().unwrap();
        assert_eq!(
            snapshot.source_hash,
            acacia_asset::hash_bytes(&externally_changed)
        );
        assert_eq!(snapshot.view.pan, [16.0, 48.0]);
        assert_eq!(snapshot.view.zoom, 0.75);
        assert!(snapshot
            .view
            .selection
            .contains(&GraphElementId::Node(fixture.node_id)));
    }

    #[test]
    fn deleting_selected_graph_element_prunes_transient_selection() {
        let mut fixture = graph_fixture();
        fixture
            .service
            .select_graph_element(Some(GraphElementId::Node(fixture.node_id)), false);

        let (result, _) = fixture
            .service
            .delete_graph_elements(vec![GraphElementId::Node(fixture.node_id)]);

        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        let snapshot = fixture.service.graph_snapshot().unwrap();
        assert!(snapshot.document.nodes.is_empty());
        assert!(snapshot.view.selection.is_empty());
        assert!(snapshot.view.primary.is_none());
    }

    #[test]
    fn html_control_property_text_is_typed_and_transactional() {
        let mut fixture = graph_fixture();

        let (result, outcome) = fixture.service.set_graph_node_property_by_text(
            &fixture.node_id.to_string(),
            "test.editor.property",
            "0.75",
        );

        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        assert!(outcome.is_some());
        assert_eq!(
            fixture
                .service
                .graph_snapshot()
                .unwrap()
                .document
                .node(fixture.node_id)
                .unwrap()
                .properties
                .get(&DescriptorKey::new("test.editor.property").unwrap()),
            Some(&GraphValue::F64(0.75))
        );

        let invalid = fixture.service.set_graph_node_property_by_text(
            &fixture.node_id.to_string(),
            "test.editor.property",
            "NaN",
        );
        assert_eq!(invalid.0.status, EditorCommandStatus::Failed);
        assert_eq!(
            fixture
                .service
                .graph_snapshot()
                .unwrap()
                .document
                .node(fixture.node_id)
                .unwrap()
                .properties
                .get(&DescriptorKey::new("test.editor.property").unwrap()),
            Some(&GraphValue::F64(0.75))
        );
    }

    fn component_property(fixture: &mut GraphFixture, property: &str) -> Option<GraphValue> {
        fixture
            .service
            .graph_snapshot()
            .unwrap()
            .document
            .node(fixture.node_id)
            .unwrap()
            .properties
            .get(&DescriptorKey::new(property).unwrap())
            .cloned()
    }

    #[test]
    fn component_edit_replaces_only_the_targeted_component() {
        let mut fixture = graph_component_fixture();
        let node = fixture.node_id.to_string();

        // (property, component index, typed text, full value expected afterwards).
        let cases = [
            ("test.editor.vec2", 1, "9", GraphValue::Vec2([1.0, 9.0])),
            (
                "test.editor.vec3",
                2,
                "9",
                GraphValue::Vec3([1.0, 2.0, 9.0]),
            ),
            (
                "test.editor.vec4",
                0,
                "9",
                GraphValue::Vec4([9.0, 2.0, 3.0, 4.0]),
            ),
            (
                "test.editor.color",
                3,
                "0.75",
                GraphValue::Color([0.1, 0.2, 0.3, 0.75]),
            ),
            (
                "test.editor.rect",
                2,
                "99",
                GraphValue::Rect([10.0, 20.0, 99.0, 40.0]),
            ),
        ];
        for (property, component, text, expected) in cases {
            let (result, outcome) = fixture
                .service
                .set_graph_node_property_component_by_text(&node, property, component, text);
            assert_eq!(result.status, EditorCommandStatus::Succeeded, "{property}");
            assert!(outcome.is_some(), "{property}");
            assert_eq!(
                component_property(&mut fixture, property),
                Some(expected),
                "{property}"
            );
        }
    }

    #[test]
    fn component_edit_rejects_out_of_range_component() {
        let mut fixture = graph_component_fixture();
        let node = fixture.node_id.to_string();

        let (result, outcome) = fixture.service.set_graph_node_property_component_by_text(
            &node,
            "test.editor.vec3",
            3,
            "9",
        );

        assert_eq!(result.status, EditorCommandStatus::Failed);
        assert!(outcome.is_none());
        assert_eq!(
            component_property(&mut fixture, "test.editor.vec3"),
            Some(GraphValue::Vec3([1.0, 2.0, 3.0]))
        );
    }

    #[test]
    fn component_edit_rejects_unparseable_and_non_finite_text() {
        let mut fixture = graph_component_fixture();
        let node = fixture.node_id.to_string();

        for text in ["not-a-number", "NaN"] {
            let (result, outcome) = fixture.service.set_graph_node_property_component_by_text(
                &node,
                "test.editor.vec2",
                0,
                text,
            );
            assert_eq!(result.status, EditorCommandStatus::Failed, "{text}");
            assert!(outcome.is_none(), "{text}");
            assert_eq!(
                component_property(&mut fixture, "test.editor.vec2"),
                Some(GraphValue::Vec2([1.0, 2.0])),
                "{text}"
            );
        }
    }

    #[test]
    fn component_edit_rejects_scalar_property() {
        let mut fixture = graph_component_fixture();
        let node = fixture.node_id.to_string();

        let (result, outcome) = fixture.service.set_graph_node_property_component_by_text(
            &node,
            "test.editor.scalar",
            0,
            "9",
        );

        assert_eq!(result.status, EditorCommandStatus::Failed);
        assert!(outcome.is_none());
        assert_eq!(
            component_property(&mut fixture, "test.editor.scalar"),
            Some(GraphValue::F64(0.5))
        );
    }

    #[cfg(feature = "editor-package-acacia-render")]
    #[test]
    fn shader_graph_creation_seeds_compilable_unlit_nodes() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
        let manifest_path = project_dir.join("acacia.toml");
        let mut manifest = std::fs::read_to_string(&manifest_path)
            .unwrap()
            .parse::<toml_edit::DocumentMut>()
            .unwrap();
        manifest["engine"]["packages"]["enabled"]
            .as_array_mut()
            .unwrap()
            .push("acacia-graph");
        std::fs::write(&manifest_path, manifest.to_string()).unwrap();

        let (result, asset_id) = service.create_shader_graph("First Shader");

        assert_eq!(
            result.status,
            EditorCommandStatus::Succeeded,
            "{}",
            result.message
        );
        assert!(asset_id.is_some());
        let snapshot = service.graph_snapshot().unwrap();
        assert_eq!(snapshot.document.domain.key.as_str(), "acacia.shader");
        assert_eq!(snapshot.document.nodes.len(), 2);
        assert_eq!(snapshot.document.edges.len(), 1);
        assert_eq!(snapshot.import_state, GraphImportState::Imported);
        assert!(snapshot.source_path.ends_with("First Shader.acaciadata"));
        let create_options = service.graph_node_create_options();
        assert!(create_options.iter().any(|option| {
            option.kind == "constant-color"
                && option.label == "Color"
                && option.category == "Constants"
        }));
        assert!(create_options
            .iter()
            .any(|option| option.kind == "sample-texture-2d"));

        let (created, outcome) = service.create_graph_node("constant-color", 128.0, 320.0);
        assert_eq!(
            created.status,
            EditorCommandStatus::Succeeded,
            "{}",
            created.message
        );
        let created_node = outcome
            .unwrap()
            .created
            .into_iter()
            .find_map(|element| match element {
                GraphElementId::Node(id) => Some(id),
                _ => None,
            })
            .unwrap();
        let snapshot = service.graph_snapshot().unwrap();
        let created_port = snapshot.document.node(created_node).unwrap().ports[0].id;
        let output_port = snapshot
            .document
            .nodes
            .iter()
            .find(|node| node.kind.key.as_str() == "acacia.shader.node.output.unlit")
            .unwrap()
            .ports
            .iter()
            .find(|port| port.definition.key.as_str() == "acacia.shader.port.unlit.color")
            .unwrap()
            .id;

        let (connected, _) =
            service.connect_graph_ports(&created_port.to_string(), &output_port.to_string());
        assert_eq!(
            connected.status,
            EditorCommandStatus::Succeeded,
            "{}",
            connected.message
        );
        let snapshot = service.graph_snapshot().unwrap();
        assert_eq!(snapshot.document.edges.len(), 1);
        assert_eq!(snapshot.document.edges[0].from.node, created_node);

        let edge = snapshot.document.edges[0].id;
        let (disconnected, _) = service.disconnect_graph_edge(&edge.to_string());
        assert_eq!(
            disconnected.status,
            EditorCommandStatus::Succeeded,
            "{}",
            disconnected.message
        );
        assert!(service.graph_snapshot().unwrap().document.edges.is_empty());

        // A domain compile failure does not roll authored source back. The
        // importer keeps the preceding valid Shader artifact as last-good.
        let (authored, outcome) = service.create_graph_node("output-unlit", 640.0, 320.0);
        assert_eq!(authored.status, EditorCommandStatus::Succeeded);
        assert!(matches!(
            outcome.unwrap().import_state,
            GraphImportState::Failed(_)
        ));
        let snapshot = service.graph_snapshot().unwrap();
        assert_eq!(snapshot.document.nodes.len(), 4);
        assert!(matches!(snapshot.import_state, GraphImportState::Failed(_)));
    }

    struct GraphEdgeFixture {
        _temp: tempfile::TempDir,
        service: EditorService,
        node_b: NodeId,
        port_b_in: PortId,
        port_b_out: PortId,
        edge_a_b: EdgeId,
        edge_b_c: EdgeId,
        edge_a_c: EdgeId,
    }

    /// Three test-domain nodes wired A->B, B->C and A->C, so a node/port
    /// disconnect has both incident edges to remove AND a non-incident edge that
    /// must survive:
    ///
    ///   A.out1 --e_ab--> B.in
    ///   B.out  --e_bc--> C.in1
    ///   A.out2 --e_ac--> C.in2   (never touches B)
    fn graph_edges_fixture() -> GraphEdgeFixture {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
        let source_file = project_dir.join("assets/graphs/edges.acaciadata");
        std::fs::create_dir_all(source_file.parent().unwrap()).unwrap();

        let make_port = |direction: PortDirection, order: i32| GraphPort {
            id: PortId::new(),
            definition: descriptor("test.editor.port").unwrap(),
            direction,
            data_type: descriptor("test.editor.type").unwrap(),
            capacity: PortCapacity::Multi,
            default_value: None,
            order,
            extensions: Default::default(),
        };
        let make_node = |position: [f32; 2], ports: Vec<GraphPort>| GraphNode {
            id: NodeId::new(),
            kind: descriptor("test.editor.node").unwrap(),
            kind_version: 1,
            position,
            authored_size: None,
            parent: None,
            properties: Default::default(),
            ports,
            extensions: Default::default(),
        };
        let make_edge =
            |from_node: NodeId, from_port: PortId, to_node: NodeId, to_port: PortId| GraphEdge {
                id: EdgeId::new(),
                kind: descriptor("test.editor.edge").unwrap(),
                from: GraphEndpoint {
                    node: from_node,
                    port: Some(from_port),
                },
                to: GraphEndpoint {
                    node: to_node,
                    port: Some(to_port),
                },
                order: None,
                properties: Default::default(),
                extensions: Default::default(),
            };

        let a_out1 = make_port(PortDirection::Output, 0);
        let a_out2 = make_port(PortDirection::Output, 1);
        let b_in = make_port(PortDirection::Input, 0);
        let b_out = make_port(PortDirection::Output, 1);
        let c_in1 = make_port(PortDirection::Input, 0);
        let c_in2 = make_port(PortDirection::Input, 1);

        let port_a_out1 = a_out1.id;
        let port_a_out2 = a_out2.id;
        let port_b_in = b_in.id;
        let port_b_out = b_out.id;
        let port_c_in1 = c_in1.id;
        let port_c_in2 = c_in2.id;

        let node_a = make_node([0.0, 0.0], vec![a_out1, a_out2]);
        let node_b = make_node([200.0, 0.0], vec![b_in, b_out]);
        let node_c = make_node([400.0, 0.0], vec![c_in1, c_in2]);
        let id_a = node_a.id;
        let id_b = node_b.id;
        let id_c = node_c.id;

        let edge_a_b = make_edge(id_a, port_a_out1, id_b, port_b_in);
        let edge_b_c = make_edge(id_b, port_b_out, id_c, port_c_in1);
        let edge_a_c = make_edge(id_a, port_a_out2, id_c, port_c_in2);
        let id_edge_a_b = edge_a_b.id;
        let id_edge_b_c = edge_b_c.id;
        let id_edge_a_c = edge_a_c.id;

        let mut document =
            GraphDocument::new(GraphId::new(), descriptor("test.editor.graph").unwrap(), 1);
        document.nodes = vec![node_a, node_b, node_c];
        document.edges = vec![edge_a_b, edge_b_c, edge_a_c];

        let canonical = GraphSourceDocument::from_graph(document).unwrap();
        std::fs::write(&source_file, canonical.source_bytes()).unwrap();

        let refreshed = service.refresh_assets();
        assert_eq!(refreshed.status, EditorCommandStatus::Succeeded);
        let asset_id = service
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/graphs/edges.acaciadata")
            .unwrap()
            .id
            .clone();
        let selected = service.select_asset(&asset_id);
        assert_eq!(selected.status, EditorCommandStatus::Succeeded);
        assert_eq!(service.graph_snapshot().unwrap().document.edges.len(), 3);

        GraphEdgeFixture {
            _temp: temp,
            service,
            node_b: id_b,
            port_b_in,
            port_b_out,
            edge_a_b: id_edge_a_b,
            edge_b_c: id_edge_b_c,
            edge_a_c: id_edge_a_c,
        }
    }

    #[test]
    fn disconnect_graph_node_edges_removes_only_incident_edges_in_one_transaction() {
        let mut fixture = graph_edges_fixture();

        let (result, outcome) = fixture
            .service
            .disconnect_graph_node_edges(&fixture.node_b.to_string());
        assert_eq!(
            result.status,
            EditorCommandStatus::Succeeded,
            "{}",
            result.message
        );
        assert!(outcome.is_some());

        // Both edges touching B are gone; the A->C edge that never touched B
        // survives, order-preserving.
        let snapshot = fixture.service.graph_snapshot().unwrap();
        let remaining: Vec<_> = snapshot.document.edges.iter().map(|edge| edge.id).collect();
        assert_eq!(remaining, vec![fixture.edge_a_c]);

        // Single transaction: ONE undo restores BOTH removed edges at once (two
        // transactions would restore only one), proving the whole fan committed
        // together.
        let undone = fixture.service.undo();
        assert_eq!(undone.status, EditorCommandStatus::Succeeded);
        let restored = fixture.service.graph_snapshot().unwrap();
        let mut ids: Vec<_> = restored.document.edges.iter().map(|edge| edge.id).collect();
        ids.sort();
        let mut expected = vec![fixture.edge_a_b, fixture.edge_b_c, fixture.edge_a_c];
        expected.sort();
        assert_eq!(ids, expected);
    }

    #[test]
    fn disconnect_graph_port_edges_removes_only_that_ports_edges() {
        let mut fixture = graph_edges_fixture();

        // Disconnecting B.in removes only e_ab; B.out's edge and A->C are left
        // untouched.
        let (result, outcome) = fixture
            .service
            .disconnect_graph_port_edges(&fixture.port_b_in.to_string());
        assert_eq!(
            result.status,
            EditorCommandStatus::Succeeded,
            "{}",
            result.message
        );
        assert!(outcome.is_some());

        let snapshot = fixture.service.graph_snapshot().unwrap();
        let mut remaining: Vec<_> = snapshot.document.edges.iter().map(|edge| edge.id).collect();
        remaining.sort();
        let mut expected = vec![fixture.edge_b_c, fixture.edge_a_c];
        expected.sort();
        assert_eq!(remaining, expected);

        // Disconnecting the sibling output port removes only its own edge.
        let (result, _) = fixture
            .service
            .disconnect_graph_port_edges(&fixture.port_b_out.to_string());
        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        let after = fixture.service.graph_snapshot().unwrap();
        let remaining: Vec<_> = after.document.edges.iter().map(|edge| edge.id).collect();
        assert_eq!(remaining, vec![fixture.edge_a_c]);

        // Each disconnect was its own transaction; one undo restores the last.
        let undone = fixture.service.undo();
        assert_eq!(undone.status, EditorCommandStatus::Succeeded);
        let restored = fixture.service.graph_snapshot().unwrap();
        let mut ids: Vec<_> = restored.document.edges.iter().map(|edge| edge.id).collect();
        ids.sort();
        let mut expected = vec![fixture.edge_b_c, fixture.edge_a_c];
        expected.sort();
        assert_eq!(ids, expected);
    }

    #[test]
    fn disconnect_graph_port_with_no_edges_is_a_noop_and_bad_ids_fail() {
        let mut fixture = graph_edges_fixture();

        // A syntactically invalid id is a validation failure, mirroring
        // disconnect_graph_edge.
        let (bad, outcome) = fixture.service.disconnect_graph_node_edges("not-a-uuid");
        assert_eq!(bad.status, EditorCommandStatus::Failed);
        assert!(outcome.is_none());

        // A well-formed but unknown node id fails rather than silently no-ops.
        let (missing, _) = fixture
            .service
            .disconnect_graph_node_edges(&NodeId::new().to_string());
        assert_eq!(missing.status, EditorCommandStatus::Failed);

        // A real port that happens to carry no edges is a clean no-op, leaving
        // every edge in place.
        fixture
            .service
            .disconnect_graph_port_edges(&fixture.port_b_in.to_string());
        let (noop, outcome) = fixture
            .service
            .disconnect_graph_port_edges(&fixture.port_b_in.to_string());
        assert_eq!(noop.status, EditorCommandStatus::NoOp);
        assert!(outcome.is_none());
    }

    /// Three unconnected test-domain nodes, exposing their element ids in the
    /// order they were authored, for set-selection coverage.
    fn graph_multi_node_fixture() -> (tempfile::TempDir, EditorService, Vec<GraphElementId>) {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
        let source_file = project_dir.join("assets/graphs/multi.acaciadata");
        std::fs::create_dir_all(source_file.parent().unwrap()).unwrap();

        let make_node = |position: [f32; 2]| GraphNode {
            id: NodeId::new(),
            kind: descriptor("test.editor.node").unwrap(),
            kind_version: 1,
            position,
            authored_size: None,
            parent: None,
            properties: Default::default(),
            ports: Vec::new(),
            extensions: Default::default(),
        };
        let node_a = make_node([0.0, 0.0]);
        let node_b = make_node([200.0, 0.0]);
        let node_c = make_node([400.0, 0.0]);
        let ids = vec![
            GraphElementId::Node(node_a.id),
            GraphElementId::Node(node_b.id),
            GraphElementId::Node(node_c.id),
        ];
        let mut document =
            GraphDocument::new(GraphId::new(), descriptor("test.editor.graph").unwrap(), 1);
        document.nodes = vec![node_a, node_b, node_c];

        let canonical = GraphSourceDocument::from_graph(document).unwrap();
        std::fs::write(&source_file, canonical.source_bytes()).unwrap();

        let refreshed = service.refresh_assets();
        assert_eq!(refreshed.status, EditorCommandStatus::Succeeded);
        let asset_id = service
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/graphs/multi.acaciadata")
            .unwrap()
            .id
            .clone();
        assert_eq!(
            service.select_asset(&asset_id).status,
            EditorCommandStatus::Succeeded
        );
        (temp, service, ids)
    }

    #[test]
    fn select_graph_elements_replaces_unions_and_tracks_primary() {
        use std::collections::BTreeSet;

        let (_temp, mut service, ids) = graph_multi_node_fixture();
        let selection = |service: &EditorService| service.graph_snapshot().unwrap().view.selection;
        let primary = |service: &EditorService| service.graph_snapshot().unwrap().view.primary;

        // A non-additive replace sets the selection exactly and recomputes the
        // primary to the greatest new element -- even when a different element was
        // previously primary (mirrors the single-select `next_back` fallback).
        assert_eq!(
            service.select_graph_elements(vec![ids[0]], false).status,
            EditorCommandStatus::Succeeded
        );
        let replace = service.select_graph_elements(vec![ids[1], ids[2]], false);
        assert_eq!(replace.status, EditorCommandStatus::Succeeded);
        assert_eq!(
            selection(&service),
            [ids[1], ids[2]].into_iter().collect::<BTreeSet<_>>()
        );
        assert_eq!(primary(&service), [ids[1], ids[2]].into_iter().max());

        // Additive union brings elements in without toggling and keeps a surviving
        // primary. Start from a single-element selection so its primary is known.
        service.select_graph_elements(vec![ids[1]], false);
        let union = service.select_graph_elements(vec![ids[0], ids[2]], true);
        assert_eq!(union.status, EditorCommandStatus::Succeeded);
        assert_eq!(
            selection(&service),
            ids.iter().copied().collect::<BTreeSet<_>>()
        );
        assert_eq!(primary(&service), Some(ids[1]));

        // Unlike the single-select additive path (which toggles), re-covering an
        // already-selected element with a union leaves it selected.
        service.select_graph_elements(vec![ids[1]], true);
        assert!(selection(&service).contains(&ids[1]));

        // An empty additive union is a no-op: selection and primary are unchanged.
        service.select_graph_elements(vec![ids[0]], false);
        service.select_graph_elements(Vec::new(), true);
        assert_eq!(
            selection(&service),
            [ids[0]].into_iter().collect::<BTreeSet<_>>()
        );
        assert_eq!(primary(&service), Some(ids[0]));

        // An empty non-additive replace clears the selection and the primary.
        service.select_graph_elements(ids.clone(), false);
        let clear = service.select_graph_elements(Vec::new(), false);
        assert_eq!(clear.status, EditorCommandStatus::Succeeded);
        assert!(selection(&service).is_empty());
        assert_eq!(primary(&service), None);

        // A set containing an unknown element is rejected whole, exactly as the
        // single-element select rejects one bad id.
        let bogus = GraphElementId::Node(NodeId::new());
        let rejected = service.select_graph_elements(vec![ids[0], bogus], false);
        assert_eq!(rejected.status, EditorCommandStatus::Failed);
    }

    #[test]
    fn copy_stores_a_fragment_without_touching_history() {
        let (_temp, mut service, ids) = graph_multi_node_fixture();
        // Nothing has been copied yet.
        assert!(!service.has_graph_clipboard());

        // Select two nodes and copy them.
        service.select_graph_elements(vec![ids[0], ids[1]], false);
        let history_before = service.snapshot().undo_label.clone();
        let copied = service.copy_graph_selection();
        assert_eq!(copied.status, EditorCommandStatus::Succeeded);

        // The clipboard now holds the fragment, and copy authored no document
        // change -- undo history is untouched.
        assert!(service.has_graph_clipboard());
        assert_eq!(service.snapshot().undo_label, history_before);

        // Its authored bounds span the two nodes: (0,0) and (200,0) -> min (0,0).
        let bounds = service.graph_clipboard_bounds().unwrap();
        assert_eq!(bounds[0], 0.0);
        assert_eq!(bounds[1], 0.0);
    }

    #[test]
    fn paste_commits_a_single_undo_step_and_selects_the_copies() {
        let (_temp, mut service, ids) = graph_multi_node_fixture();
        assert_eq!(service.graph_snapshot().unwrap().document.nodes.len(), 3);

        service.select_graph_elements(vec![ids[0], ids[1]], false);
        service.copy_graph_selection();
        let (result, outcome) = service.paste_graph_clipboard([40.0, 40.0]);
        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        let outcome = outcome.unwrap();

        // Two unconnected nodes were pasted (no edge rides along).
        let created: Vec<GraphElementId> = outcome
            .created
            .iter()
            .copied()
            .filter(|element| matches!(element, GraphElementId::Node(_)))
            .collect();
        assert_eq!(created.len(), 2);

        let snapshot = service.graph_snapshot().unwrap();
        assert_eq!(snapshot.document.nodes.len(), 5);
        // The pasted nodes replaced the selection.
        assert_eq!(snapshot.view.selection.len(), 2);
        assert!(created
            .iter()
            .all(|element| snapshot.view.selection.contains(element)));

        // ONE undo removes BOTH pasted nodes at once -- proving one transaction.
        assert_eq!(service.undo().status, EditorCommandStatus::Succeeded);
        assert_eq!(service.graph_snapshot().unwrap().document.nodes.len(), 3);
    }

    #[test]
    fn duplicate_offsets_selects_copies_and_leaves_the_clipboard_untouched() {
        let (_temp, mut service, ids) = graph_multi_node_fixture();

        // Prime the clipboard with node C (at 400,0) so we can prove duplicate
        // does not overwrite it.
        service.select_graph_elements(vec![ids[2]], false);
        service.copy_graph_selection();
        let clipboard_before = service.graph_clipboard_bounds();
        assert_eq!(clipboard_before.unwrap()[0], 400.0);

        // Select node A (at 0,0) and duplicate it with the fixed [40,40] nudge.
        service.select_graph_elements(vec![ids[0]], false);
        let (result, outcome) = service.duplicate_graph_selection([40.0, 40.0]);
        assert_eq!(result.status, EditorCommandStatus::Succeeded);
        let outcome = outcome.unwrap();

        let created: Vec<GraphElementId> = outcome
            .created
            .iter()
            .copied()
            .filter(|element| matches!(element, GraphElementId::Node(_)))
            .collect();
        assert_eq!(created.len(), 1);
        let GraphElementId::Node(new_id) = created[0] else {
            unreachable!("filtered to nodes")
        };

        let snapshot = service.graph_snapshot().unwrap();
        // The original moved nowhere; the duplicate landed at (0,0)+[40,40].
        assert_eq!(
            snapshot.document.node(new_id).unwrap().position,
            [40.0, 40.0]
        );
        // The duplicate became the selection.
        assert_eq!(
            snapshot.view.selection,
            [created[0]]
                .into_iter()
                .collect::<std::collections::BTreeSet<_>>()
        );

        // The stored clipboard still holds node C -- duplicate used a LOCAL copy.
        assert!(service.has_graph_clipboard());
        assert_eq!(service.graph_clipboard_bounds(), clipboard_before);
    }

    #[test]
    fn empty_copy_and_empty_paste_and_bad_offset_fail_cleanly() {
        let (_temp, mut service, ids) = graph_multi_node_fixture();

        // Copying with nothing selected is a clean no-op; the clipboard stays
        // empty.
        assert_eq!(
            service.copy_graph_selection().status,
            EditorCommandStatus::NoOp
        );
        assert!(!service.has_graph_clipboard());

        // Pasting an empty clipboard is a no-op that authors no change.
        let nodes_before = service.graph_snapshot().unwrap().document.nodes.len();
        let (paste, outcome) = service.paste_graph_clipboard([40.0, 40.0]);
        assert_eq!(paste.status, EditorCommandStatus::NoOp);
        assert!(outcome.is_none());
        assert_eq!(
            service.graph_snapshot().unwrap().document.nodes.len(),
            nodes_before
        );

        // Duplicating with nothing selected is likewise a no-op.
        let (dup, dup_outcome) = service.duplicate_graph_selection([40.0, 40.0]);
        assert_eq!(dup.status, EditorCommandStatus::NoOp);
        assert!(dup_outcome.is_none());

        // A non-finite offset is a validation failure, not a panic.
        service.select_graph_elements(vec![ids[0]], false);
        service.copy_graph_selection();
        let (bad, bad_outcome) = service.paste_graph_clipboard([f32::NAN, 0.0]);
        assert_eq!(bad.status, EditorCommandStatus::Failed);
        assert!(bad_outcome.is_none());
    }
}
