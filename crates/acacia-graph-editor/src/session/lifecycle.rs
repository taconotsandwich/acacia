use acacia_graph::PropertyDescriptor;

use super::*;

impl<S: Borrow<EditorSession>> GraphSession<S> {
    /// Snapshot the currently open authored Graph, if the selected asset is a
    /// `type = "Graph"` source. The snapshot is a clone so render projections
    /// cannot mutate editor authoring state behind the transaction boundary.
    pub fn graph_snapshot(&self) -> Option<GraphEditorSnapshot> {
        let mut snapshot = self.graph().session.as_ref()?.snapshot();
        snapshot.schema = self
            .graph()
            .schemas
            .shared(&snapshot.document.domain.key)
            .cloned();
        Some(snapshot)
    }

    /// The node palette for the open Graph: the node kinds its domain's
    /// schema declares that may stand in the region the view stands in. A
    /// domain no editor declares offers the kinds the document already holds.
    pub fn graph_node_create_options(&self) -> Vec<GraphNodeCreateOption> {
        let Some(session) = self.graph().session.as_ref() else {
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
    /// Pure read-only query: the choices the domain's schema declares for the
    /// property, else the distinct `GraphValue::Enum` values authored for it
    /// across the document. A value the target node holds is always included
    /// and flagged `selected`; while it holds none, nothing is. A field that
    /// names a variable offers the document's variables instead. Returns an
    /// empty vec when no graph is open, the node or property id is invalid or
    /// unknown, or the property is not an enum, so a bad id simply never opens
    /// the popover. Never commits, transacts, or reprojects.
    pub fn graph_node_property_options(&self, node: &str, property: &str) -> Vec<GraphEnumOption> {
        let Ok(node_id) = node.parse::<NodeId>() else {
            return Vec::new();
        };
        let Ok(property_key) = DescriptorKey::new(property) else {
            return Vec::new();
        };
        let Some(session) = self.graph().session.as_ref() else {
            return Vec::new();
        };
        let graph = session.source().graph();
        let Some(target) = graph.node(node_id) else {
            return Vec::new();
        };
        let declared = self
            .graph()
            .schemas
            .declared_property(graph, target, &property_key);
        if let Some((declared, source)) =
            declared.and_then(|declared| Some((declared, declared.choice_source.as_ref()?)))
        {
            return self.sourced_options(target, declared, source);
        }
        if let Some(GraphValue::Variable(held)) =
            self.graph()
                .schemas
                .field_value(graph, target, &property_key)
        {
            return self.variable_options(graph, held, declared.map(|field| &field.value_type));
        }
        enum_options(
            target.properties.get(&property_key),
            declared,
            graph
                .nodes
                .iter()
                .filter_map(|node| node.properties.get(&property_key)),
        )
    }
}

impl<S: BorrowMut<EditorSession>> GraphSession<S> {
    /// Select and open a Graph source. Ordinary runtime assets cannot be opened
    /// through this route even when they were compiled from a Graph.
    pub fn open_graph_asset(&mut self, asset_id: &str) -> EditorCommandResult {
        self.editor_mut()
            .edit_context()
            .state()
            .select_asset(asset_id);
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
            .graph()
            .session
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
        let selected = self.editor().editor_state().snapshot().selected_asset_id;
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
        let had_session = self.clear_graph_session();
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

    /// Create a Graph asset named `name` from the template `template` that a
    /// domain's schema declares, then select and open it. The creation is one
    /// undo step.
    pub fn create_graph_from_template(
        &mut self,
        template: &str,
        name: &str,
    ) -> (EditorCommandResult, Option<String>) {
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
        match self.editor_mut().edit_context().project(|service, state| {
            project::create_graph_asset(service, state, name, &template_document)
        }) {
            Ok((path, asset_id, operation)) => {
                self.editor_mut().edit_context().record(operation);
                let asset_id = asset_id.to_string();
                self.editor_mut()
                    .edit_context()
                    .state()
                    .select_asset(&asset_id);
                match self.open_graph_session(&asset_id, false) {
                    Ok(()) => (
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

    pub(super) fn sync_graph_for_selected_asset(
        &mut self,
        asset_id: &str,
    ) -> Result<bool, GraphAuthoringError> {
        let is_graph = self.editor().editor_state().assets().iter().any(|asset| {
            asset.id == asset_id
                && asset.data_type_name.as_deref() == Some(acacia_graph::GRAPH_SOURCE_TYPE)
        });
        if !is_graph {
            self.clear_graph_session();
            return Ok(false);
        }
        self.open_graph_session(asset_id, true)?;
        Ok(true)
    }

    /// End the open Graph's session, if any, and the previews of its document.
    pub(super) fn clear_graph_session(&mut self) -> bool {
        let Some(session) = self.graph_mut().session.take() else {
            return false;
        };
        self.editor_mut()
            .edit_context()
            .document_closed(PreviewSubject::Asset(session.asset_id()));
        true
    }

    /// Keep an open Graph aligned with registry refreshes, moves, renames, and
    /// deletes. Invalid externally edited bytes leave the previous snapshot in
    /// place and surface a warning; the next authored commit will still fail
    /// its exact-byte conflict check until the user explicitly reloads or fixes
    /// the source.
    pub(super) fn sync_graph_session_after_assets_changed(&mut self) {
        let selected = self.editor().editor_state().snapshot().selected_asset_id;
        if let Err(error) = self.sync_graph_for_selected_asset(&selected) {
            self.editor_mut().edit_context().state().report_warn(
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
        let Some(session) = self.graph().session.as_ref() else {
            let selected = self.editor().editor_state().snapshot().selected_asset_id;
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
        };
        let asset_id = session.asset_id();
        let source_path = session.source_path().to_path_buf();
        let affected = replay.affected_asset_ids.contains(&asset_id)
            || replay.affected_paths.contains(&source_path);
        if !affected {
            return;
        }
        // Undoing the Graph's creation takes its source away, and the Graph
        // closes with it.
        let asset_id = asset_id.to_string();
        if !self
            .editor()
            .editor_state()
            .assets()
            .iter()
            .any(|asset| asset.id == asset_id)
        {
            self.clear_graph_session();
            return;
        }
        if let Err(error) = self.open_graph_session(&asset_id, true) {
            self.clear_graph_session();
            self.editor_mut().edit_context().state().report_warn(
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
        let (id, source_path, source) =
            project::open_graph_asset_source(self.editor().editor_state(), asset_id)?;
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
        let existing = self.graph_mut().session.take();
        let closed = existing
            .as_ref()
            .map(GraphEditorSession::asset_id)
            .filter(|existing| *existing != id);
        self.graph_mut().session = Some(match existing {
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
        self.refresh_graph_diagnostics();
        if let Some(closed) = closed {
            self.editor_mut()
                .edit_context()
                .document_closed(PreviewSubject::Asset(closed));
        }
        Ok(())
    }

    pub(super) fn report_graph_error(
        &mut self,
        prefix: &str,
        error: GraphAuthoringError,
    ) -> EditorCommandResult {
        let kind = match &error {
            GraphAuthoringError::Project(error) => {
                acacia_editor::session::project_error_kind(error)
            }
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
        self.editor_mut()
            .edit_context()
            .state()
            .report_error(&message, "graph");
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
