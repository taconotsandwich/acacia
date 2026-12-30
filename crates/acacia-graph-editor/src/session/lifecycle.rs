use acacia_graph::PropertyDescriptor;

use super::*;

impl<S: Borrow<EditorSession>> GraphSession<S> {
    /// Identifier of the active graph session, if any graph is open.
    pub fn active_session_id(&self) -> Option<GraphSessionId> {
        self.graph().active
    }

    /// Summaries of all currently open graph sessions, in deterministic
    /// [`GraphSessionId`] order.
    pub fn open_sessions(&self) -> Vec<GraphSessionSummary> {
        let active = self.graph().active;
        self.graph()
            .sessions
            .iter()
            .map(|(&session_id, session)| GraphSessionSummary {
                session_id,
                asset_id: session.asset_id(),
                source_path: session.source_path().to_path_buf(),
                domain: session.source().graph().domain.key.to_string(),
                revision: session.revision(),
                active: active == Some(session_id),
            })
            .collect()
    }

    /// Identifier of the graph session embedded in `window_id`, if any.
    pub fn embedded_session_for_window(&self, window_id: &str) -> Option<GraphSessionId> {
        self.graph().embedded_windows.get(window_id).copied()
    }

    /// Snapshot one open graph session by id, or `None` if `session_id` is not
    /// open.
    pub fn snapshot_for_session(&self, session_id: GraphSessionId) -> Option<GraphEditorSnapshot> {
        let mut snapshot = self.graph().session(session_id)?.snapshot();
        snapshot.schema = self.graph().schemas.shared(&snapshot.document.domain.key).cloned();
        Some(snapshot)
    }

    /// Snapshot the currently active authored Graph, if the selected asset is a
    /// `type = "Graph"` source. The snapshot is a clone so render projections
    /// cannot mutate editor authoring state behind the transaction boundary.
    pub fn graph_snapshot(&self) -> Option<GraphEditorSnapshot> {
        let session_id = self.graph().active?;
        self.snapshot_for_session(session_id)
    }

    /// The node palette for one open graph session.
    pub fn node_create_options_for_session(&self, session_id: GraphSessionId) -> Vec<GraphNodeCreateOption> {
        let Some(session) = self.graph().session(session_id) else {
            return Vec::new();
        };
        let graph = session.source().graph();
        if let Some(schema) = self.graph().schemas.get(&graph.domain.key) {
            let container = session.region().and_then(|region| graph.node(region));
            return schema
                .nodes
                .iter()
                .filter(|kind| kind.allows_parent(container.map(|node| &node.kind)))
                .map(|kind| {
                    GraphNodeCreateOption::new(
                        kind.reference.key.to_string(),
                        kind.title.clone(),
                        kind.category.clone(),
                    )
                })
                .collect();
        }
        let mut options = BTreeMap::<String, GraphNodeCreateOption>::new();
        for node in &graph.nodes {
            let kind = node.kind.key.to_string();
            options.entry(kind.clone()).or_insert_with(|| {
                GraphNodeCreateOption::new(kind, descriptor_display_label(node.kind.key.as_str()), "Graph")
            });
        }
        options.into_values().collect()
    }

    /// The node palette for the active Graph: the node kinds its domain's
    /// schema declares that may stand in the region the view stands in. A
    /// domain no editor declares offers the kinds the document already holds.
    pub fn graph_node_create_options(&self) -> Vec<GraphNodeCreateOption> {
        let Some(session_id) = self.graph().active else {
            return Vec::new();
        };
        self.node_create_options_for_session(session_id)
    }

    /// The selectable options for an enum-valued node property in the open Graph.
    pub fn graph_node_property_options(&self, node: &str, property: &str) -> Vec<GraphEnumOption> {
        let Ok(node_id) = node.parse::<NodeId>() else {
            return Vec::new();
        };
        let Ok(property_key) = DescriptorKey::new(property) else {
            return Vec::new();
        };
        let Some(session) = self.graph().active_session() else {
            return Vec::new();
        };
        let graph = session.source().graph();
        let Some(target) = graph.node(node_id) else {
            return Vec::new();
        };
        let declared = self.graph().schemas.declared_property(graph, target, &property_key);
        if let Some((declared, source)) =
            declared.and_then(|declared| Some((declared, declared.choice_source.as_ref()?)))
        {
            return self.sourced_options(target, declared, source);
        }
        if let Some(GraphValue::Variable(held)) = self.graph().schemas.field_value(graph, target, &property_key) {
            return self.variable_options(graph, held, declared.map(|field| &field.value_type));
        }
        enum_options(
            target.properties.get(&property_key),
            declared,
            graph.nodes.iter().filter_map(|node| node.properties.get(&property_key)),
        )
    }
}

impl<S: BorrowMut<EditorSession>> GraphSession<S> {
    /// Select and open a Graph source in the active session (allocating one if
    /// none is active). Ordinary runtime assets cannot be opened through this
    /// route even when they were compiled from a Graph.
    pub fn open_graph_asset(&mut self, asset_id: &str) -> EditorCommandResult {
        self.editor_mut().edit_context().state().select_asset(asset_id);
        match self.open_graph_session(asset_id, false) {
            Ok(_) => EditorCommandResult::succeeded(
                format!("Opened Graph asset {asset_id}."),
                "graph",
                GRAPH_REFRESH_HINTS.to_vec(),
            ),
            Err(error) => self.report_graph_error("Open Graph failed", error),
        }
    }

    /// Open a Graph source in a new concurrent session, keeping any already-open
    /// sessions intact, and activate the new session.
    pub fn open_graph_in_new_session(&mut self, asset_id: &str) -> (EditorCommandResult, Option<GraphSessionId>) {
        self.editor_mut().edit_context().state().select_asset(asset_id);
        match self.open_graph_into_session(None, asset_id, false) {
            Ok(session_id) => (
                EditorCommandResult::succeeded(
                    format!("Opened Graph asset {asset_id} in session {session_id}."),
                    "graph",
                    GRAPH_REFRESH_HINTS.to_vec(),
                ),
                Some(session_id),
            ),
            Err(error) => (self.report_graph_error("Open Graph failed", error), None),
        }
    }

    /// Switch the active graph session to an already-open `session_id`.
    pub fn set_active_session(&mut self, session_id: GraphSessionId) -> EditorCommandResult {
        if !self.graph().sessions.contains_key(&session_id) {
            return self.report_graph_error(
                "Activate Graph session failed",
                GraphAuthoringError::UnknownSession(session_id),
            );
        }
        self.graph_mut().active = Some(session_id);
        EditorCommandResult::succeeded(
            format!("Activated Graph session {session_id}."),
            "graph",
            GRAPH_REFRESH_HINTS.to_vec(),
        )
    }

    /// Bind an open graph session to an editor window id and make it active.
    pub fn embed_session_in_window(&mut self, session_id: GraphSessionId, window_id: &str) -> EditorCommandResult {
        let trimmed = window_id.trim();
        if trimmed.is_empty() || trimmed != window_id {
            return self.report_graph_error(
                "Embed Graph session failed",
                GraphAuthoringError::InvalidEdit(
                    "window id must be non-empty without surrounding whitespace".to_string(),
                ),
            );
        }
        if !self.graph().sessions.contains_key(&session_id) {
            return self.report_graph_error(
                "Embed Graph session failed",
                GraphAuthoringError::UnknownSession(session_id),
            );
        }
        let domain = self.graph_mut();
        domain.embedded_windows.insert(window_id.to_owned(), session_id);
        domain.active = Some(session_id);
        EditorCommandResult::succeeded(
            format!("Embedded Graph session {session_id} in window {window_id}."),
            "graph",
            GRAPH_REFRESH_HINTS.to_vec(),
        )
    }

    /// Reload one open graph session from disk by id.
    pub fn reload_session(&mut self, session_id: GraphSessionId) -> EditorCommandResult {
        let Some(asset_id) = self
            .graph()
            .session(session_id)
            .map(|session| session.asset_id().to_string())
        else {
            return self.report_graph_error("Reload Graph failed", GraphAuthoringError::UnknownSession(session_id));
        };
        match self.open_graph_into_session(Some(session_id), &asset_id, true) {
            Ok(_) => EditorCommandResult::succeeded(
                format!("Reloaded Graph asset {asset_id}."),
                "graph",
                GRAPH_REFRESH_HINTS.to_vec(),
            ),
            Err(error) => self.report_graph_error("Reload Graph failed", error),
        }
    }

    /// Reload the active Graph from disk. This is the explicit recovery path
    /// after an external-source conflict and deliberately keeps only transient
    /// view state, never an obsolete authored model.
    pub fn reload_graph_asset(&mut self) -> EditorCommandResult {
        let Some(session_id) = self.graph().active else {
            return self.report_graph_error("Reload Graph failed", GraphAuthoringError::NoOpenGraph);
        };
        self.reload_session(session_id)
    }

    /// Synchronize the editor Graph session with the selected asset. Selecting
    /// a non-Graph asset closes the active authoring session; it does not expose
    /// a mutation API for compiled runtime assets.
    pub fn sync_selected_graph(&mut self) -> EditorCommandResult {
        let selected = self.editor().editor_state().selected_asset_id().to_owned();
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

    /// Close one open graph session by id, leaving other open sessions intact.
    pub fn close_session(&mut self, session_id: GraphSessionId) -> EditorCommandResult {
        if !self.graph().sessions.contains_key(&session_id) {
            return self.report_graph_error("Close Graph failed", GraphAuthoringError::UnknownSession(session_id));
        }
        self.remove_graph_session(session_id);
        EditorCommandResult::succeeded(
            format!("Closed Graph session {session_id}."),
            "graph",
            GRAPH_REFRESH_HINTS.to_vec(),
        )
    }

    /// Close the active editor Graph session without modifying its asset.
    pub fn close_graph_asset(&mut self) -> EditorCommandResult {
        let had_session = self.clear_graph_session();
        if had_session {
            EditorCommandResult::succeeded("Closed Graph asset.", "graph", GRAPH_REFRESH_HINTS.to_vec())
        } else {
            EditorCommandResult::no_op("No Graph asset is open.", "graph", GRAPH_REFRESH_HINTS.to_vec())
        }
    }

    /// Create a Graph asset named `name` from the template `template` that a
    /// domain's schema declares, then select and open it. The creation is one
    /// undo step.
    pub fn create_graph_from_template(&mut self, template: &str, name: &str) -> (EditorCommandResult, Option<String>) {
        let Some(template_document) = self.graph_template(template).cloned() else {
            return (
                self.report_graph_error(
                    "Graph create failed",
                    GraphAuthoringError::InvalidEdit(format!(
                        "no loaded graph editor declares the template '{template}'"
                    )),
                ),
                None,
            );
        };
        match self
            .editor_mut()
            .edit_context()
            .project(|service, state| project::create_graph_asset(service, state, name, &template_document))
        {
            Ok((path, asset_id, operation)) => {
                self.editor_mut().edit_context().record(operation);
                let asset_id = asset_id.to_string();
                self.editor_mut().edit_context().state().select_asset(&asset_id);
                match self.open_graph_session(&asset_id, false) {
                    Ok(_) => (
                        EditorCommandResult::succeeded(
                            format!("Created Graph asset {path}."),
                            "graph",
                            GRAPH_REFRESH_HINTS.to_vec(),
                        ),
                        Some(asset_id),
                    ),
                    Err(error) => (self.report_graph_error("Open Graph failed", error), None),
                }
            }
            Err(error) => (self.report_graph_error("Graph create failed", error), None),
        }
    }

    pub(super) fn sync_graph_for_selected_asset(&mut self, asset_id: &str) -> Result<bool, GraphAuthoringError> {
        let is_graph = self.editor().editor_state().assets().iter().any(|asset| {
            asset.id == asset_id && asset.data_type_name.as_deref() == Some(acacia_graph::GRAPH_SOURCE_TYPE)
        });
        if !is_graph {
            self.clear_graph_session();
            return Ok(false);
        }
        self.open_graph_session(asset_id, true)?;
        Ok(true)
    }

    /// End the active Graph's session, if any, and the previews of its document
    /// when no other open session still holds that asset.
    pub(super) fn clear_graph_session(&mut self) -> bool {
        let Some(active) = self.graph().active else {
            return false;
        };
        self.remove_graph_session(active)
    }

    fn remove_graph_session(&mut self, session_id: GraphSessionId) -> bool {
        let domain = self.graph_mut();
        domain.debug_targets.remove(&session_id);
        domain.last_live_sessions.remove(&session_id);
        domain.failed_previews.retain(|(sid, _), _| *sid != session_id);
        domain.panel_preview_stamps.remove(&session_id);
        domain.embedded_windows.retain(|_, embedded| *embedded != session_id);
        let Some(session) = domain.sessions.remove(&session_id) else {
            return false;
        };
        if domain.active == Some(session_id) {
            domain.active = domain.sessions.keys().next().copied();
        }
        let asset_id = session.asset_id();
        let still_open = domain.sessions.values().any(|other| other.asset_id() == asset_id);
        if !still_open {
            self.editor_mut()
                .edit_context()
                .document_closed(PreviewSubject::Asset(asset_id));
        }
        true
    }

    /// Keep an open Graph aligned with registry refreshes, moves, renames, and
    /// deletes. Invalid externally edited bytes leave the previous snapshot in
    /// place and surface a warning; the next authored commit will still fail
    /// its exact-byte conflict check until the user explicitly reloads or fixes
    /// the source.
    pub(super) fn sync_graph_session_after_assets_changed(&mut self) {
        let selected = self.editor().editor_state().selected_asset_id().to_owned();
        if let Err(error) = self.sync_graph_for_selected_asset(&selected) {
            self.editor_mut().edit_context().state().report_warn(
                format!("Graph session could not synchronize after asset refresh: {error}"),
                "graph",
            );
        }
    }

    pub(super) fn reload_graph_after_history_replay(&mut self, replay: Option<&EditorHistoryReplay>) {
        let Some(replay) = replay else {
            return;
        };
        if self.graph().sessions.is_empty() {
            let selected = self.editor().editor_state().selected_asset_id().to_owned();
            let selected_id = selected.parse().ok();
            if selected_id.is_some_and(|id| replay.affected_asset_ids.contains(&id))
                && let Err(error) = self.sync_graph_for_selected_asset(&selected)
            {
                self.editor_mut().edit_context().state().report_warn(
                    format!("Graph session could not reopen after history replay: {error}"),
                    "graph",
                );
            }
            return;
        }
        let affected_sessions: Vec<(GraphSessionId, String)> = self
            .graph()
            .sessions
            .iter()
            .filter_map(|(&session_id, session)| {
                let asset_id = session.asset_id();
                let source_path = session.source_path().to_path_buf();
                let affected =
                    replay.affected_asset_ids.contains(&asset_id) || replay.affected_paths.contains(&source_path);
                affected.then(|| (session_id, asset_id.to_string()))
            })
            .collect();
        for (session_id, asset_id) in affected_sessions {
            // Undoing the Graph's creation takes its source away, and the Graph
            // closes with it.
            if !self
                .editor()
                .editor_state()
                .assets()
                .iter()
                .any(|asset| asset.id == asset_id)
            {
                self.remove_graph_session(session_id);
                continue;
            }
            if let Err(error) = self.open_graph_into_session(Some(session_id), &asset_id, true) {
                self.remove_graph_session(session_id);
                self.editor_mut()
                    .edit_context()
                    .state()
                    .report_warn(format!("Graph session closed after history replay: {error}"), "graph");
            }
        }
    }

    fn open_graph_session(
        &mut self,
        asset_id: &str,
        preserve_view: bool,
    ) -> Result<GraphSessionId, GraphAuthoringError> {
        let target = self.graph().active;
        self.open_graph_into_session(target, asset_id, preserve_view)
    }

    fn open_graph_into_session(
        &mut self,
        target: Option<GraphSessionId>,
        asset_id: &str,
        preserve_view: bool,
    ) -> Result<GraphSessionId, GraphAuthoringError> {
        let (id, source_path, source) = project::open_graph_asset_source(self.editor().editor_state(), asset_id)?;
        let import_state = self
            .editor()
            .editor_state()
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
        let session_id = target.unwrap_or_default();
        let existing = target.and_then(|existing_id| self.graph_mut().sessions.remove(&existing_id));
        let closed = existing
            .as_ref()
            .map(GraphEditorSession::asset_id)
            .filter(|existing| *existing != id);
        if closed.is_some() {
            let domain = self.graph_mut();
            domain.debug_targets.remove(&session_id);
            domain.last_live_sessions.remove(&session_id);
            domain.failed_previews.retain(|(sid, _), _| *sid != session_id);
            domain.panel_preview_stamps.remove(&session_id);
        }
        let updated = match existing {
            Some(mut session) if preserve_view && session.asset_id() == id => {
                let revision = session.revision().saturating_add(1);
                let import_state = if session.source_hash() == acacia_asset::hash_bytes(source.source_bytes()) {
                    session.import_state().clone()
                } else {
                    import_state
                };
                session.replace_source(source_path, source, revision, import_state);
                session
            }
            _ => GraphEditorSession::new(id, source_path, source, import_state),
        };
        let domain = self.graph_mut();
        domain.sessions.insert(session_id, updated);
        if target.is_none() || domain.active.is_none() {
            domain.active = Some(session_id);
        }
        self.refresh_session_diagnostics(session_id);
        if let Some(closed) = closed {
            let still_open = self.graph().sessions.values().any(|other| other.asset_id() == closed);
            if !still_open {
                self.editor_mut()
                    .edit_context()
                    .document_closed(PreviewSubject::Asset(closed));
            }
        }
        Ok(session_id)
    }

    pub(super) fn report_graph_error(&mut self, prefix: &str, error: GraphAuthoringError) -> EditorCommandResult {
        let kind = match &error {
            GraphAuthoringError::Project(error) => acacia_editor::session::project_error_kind(error),
            GraphAuthoringError::IO(_) => EditorCommandErrorKind::IO,
            GraphAuthoringError::NoOpenGraph | GraphAuthoringError::UnknownSession(_) => EditorCommandErrorKind::State,
            GraphAuthoringError::ExternalSourceChange(_) | GraphAuthoringError::NotGraphAsset(_) => {
                EditorCommandErrorKind::Asset
            }
            GraphAuthoringError::GraphSource(_)
            | GraphAuthoringError::SourceApply(_)
            | GraphAuthoringError::Transaction(_)
            | GraphAuthoringError::InvalidAssetId(_)
            | GraphAuthoringError::InvalidElementId(_)
            | GraphAuthoringError::InvalidEdit(_) => EditorCommandErrorKind::Validation,
        };
        let message = format!("{prefix}: {error}");
        self.editor_mut().edit_context().state().report_error(&message, "graph");
        EditorCommandResult::failed(message, "graph", kind, GRAPH_REFRESH_HINTS.to_vec())
    }
}

/// The options of an enum field: the choices `declared` names, else the values
/// `authored` across the document. A value the field's owner holds is always among
/// them and flagged `selected`; while it holds none, nothing is. Empty for a value
/// that is not an enum.
pub(super) fn enum_options<'a>(
    held: Option<&GraphValue>,
    declared: Option<&PropertyDescriptor>,
    authored: impl Iterator<Item = &'a GraphValue>,
) -> Vec<GraphEnumOption> {
    let current = match held {
        Some(GraphValue::Enum(current)) => Some(current),
        Some(_) => return Vec::new(),
        None => None,
    };
    if let Some(declared) = declared.filter(|declared| !declared.choices.is_empty()) {
        let mut options: Vec<_> = declared
            .choices
            .iter()
            .map(|choice| GraphEnumOption {
                selected: current == Some(&choice.value.key),
                label: choice.display_name.clone(),
                value: choice.value.key.to_string(),
            })
            .collect();
        if let Some(current) = current
            && !options.iter().any(|option| option.selected)
        {
            options.push(GraphEnumOption {
                selected: true,
                label: descriptor_display_label(current.as_str()),
                value: current.to_string(),
            });
        }
        return options;
    }
    let Some(current) = current else {
        return Vec::new();
    };
    let mut values = BTreeSet::<DescriptorKey>::new();
    values.insert(current.clone());
    for value in authored {
        if let GraphValue::Enum(value) = value {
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

fn descriptor_display_label(key: &str) -> String {
    let tail = key.rsplit('.').next().unwrap_or(key);
    let mut label = String::new();
    for (index, word) in tail.split(['_', '-']).filter(|word| !word.is_empty()).enumerate() {
        if index > 0 {
            label.push(' ');
        }
        let mut characters = word.chars();
        if let Some(first) = characters.next() {
            label.extend(first.to_uppercase());
            label.extend(characters);
        }
    }
    if label.is_empty() { key.to_string() } else { label }
}
