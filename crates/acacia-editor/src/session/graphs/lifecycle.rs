use super::*;

impl EditorSession {
    /// Snapshot the currently open authored Graph, if the selected asset is a
    /// `type = "Graph"` source. The snapshot is a clone so render projections
    /// cannot mutate editor authoring state behind the transaction boundary.
    pub fn graph_snapshot(&self) -> Option<GraphEditorSnapshot> {
        self.graph
            .session
            .as_ref()
            .map(GraphEditorSession::snapshot)
    }

    /// Domain-owned node palette for the open Graph. Unknown domains expose
    /// kinds already present in the document until their package installs a
    /// richer schema provider; the shell never hard-codes domain descriptors.
    pub fn graph_node_create_options(&self) -> Vec<GraphNodeCreateOption> {
        let Some(session) = self.graph.session.as_ref() else {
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
        let Some(session) = self.graph.session.as_ref() else {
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
        self.workspace.state.select_asset(asset_id);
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
            .graph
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
        let selected = self.workspace.state.snapshot().selected_asset_id;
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
        let had_session = self.graph.session.take().is_some();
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

    #[cfg(feature = "editor-package-acacia-rendering")]
    pub fn create_shader_graph(&mut self, name: &str) -> (EditorCommandResult, Option<String>) {
        let service = match self.project_import_service() {
            Ok(service) => service,
            Err(error) => {
                return (
                    self.report_project_error("Shader Graph create failed", "graph", error),
                    None,
                );
            }
        };
        match project::create_shader_graph_asset(&service, &mut self.workspace.state, name) {
            Ok((path, asset_id)) => {
                let asset_id = asset_id.to_string();
                self.workspace.state.select_asset(&asset_id);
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

    pub(in crate::session) fn sync_graph_for_selected_asset(
        &mut self,
        asset_id: &str,
    ) -> Result<bool, GraphAuthoringError> {
        let is_graph = self.workspace.state.assets().iter().any(|asset| {
            asset.id == asset_id
                && asset.data_type_name.as_deref() == Some(acacia_graph::GRAPH_SOURCE_TYPE)
        });
        if !is_graph {
            self.graph.session = None;
            return Ok(false);
        }
        self.open_graph_session(asset_id, true)?;
        Ok(true)
    }

    pub(in crate::session) fn clear_graph_session(&mut self) {
        self.graph.session = None;
    }

    /// Keep an open Graph aligned with registry refreshes, moves, renames, and
    /// deletes. Invalid externally edited bytes leave the previous snapshot in
    /// place and surface a warning; the next authored commit will still fail
    /// its exact-byte conflict check until the user explicitly reloads or fixes
    /// the source.
    pub(in crate::session) fn sync_graph_session_after_assets_changed(&mut self) {
        let selected = self.workspace.state.snapshot().selected_asset_id;
        if let Err(error) = self.sync_graph_for_selected_asset(&selected) {
            self.workspace.state.report_warn(
                format!("Graph session could not synchronize after asset refresh: {error}"),
                "graph",
            );
        }
    }

    pub(in crate::session) fn reload_graph_after_history_replay(
        &mut self,
        replay: Option<&EditorHistoryReplay>,
    ) {
        let Some(replay) = replay else {
            return;
        };
        let Some(session) = self.graph.session.as_ref() else {
            let selected = self.workspace.state.snapshot().selected_asset_id;
            let selected_id = selected.parse().ok();
            if selected_id.is_some_and(|id| replay.affected_asset_ids.contains(&id)) {
                if let Err(error) = self.sync_graph_for_selected_asset(&selected) {
                    self.workspace.state.report_warn(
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
            self.graph.session = None;
            self.workspace.state.report_warn(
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
            project::open_graph_asset_source(&self.workspace.state, asset_id)?;
        let import_state = self
            .workspace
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
        let existing = self.graph.session.take();
        self.graph.session = Some(match existing {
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

    pub(super) fn report_graph_error(
        &mut self,
        prefix: &str,
        error: GraphAuthoringError,
    ) -> EditorCommandResult {
        let kind = match &error {
            GraphAuthoringError::Project(error) => crate::session::project_error_kind(error),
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
        self.workspace.state.report_error(&message, "graph");
        EditorCommandResult::failed(message, "graph", kind, GRAPH_REFRESH_HINTS.to_vec())
    }
}

#[cfg(feature = "editor-package-acacia-rendering")]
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

#[cfg(not(feature = "editor-package-acacia-rendering"))]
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
