use acacia_api_desc::ComponentDescriptor;
use acacia_api_manifest::DescriptorManifest;
use acacia_node::{
    NodeData, NodeError, NodeFile, NodeHeader, NodeSettings, TransformData2D, TransformData3D,
};
use uuid::Uuid;

use super::node_instances::canonicalized_authored_nodes;
use super::script_field_defaults::rename_former_script_layer_keys;
use super::script_model::merged_script_behaviors;
use super::{
    AssetEntry, ConsoleEntry, EditorCommand, EditorState, EditorStateError, NODE_FILE_FORMAT, Node,
    NodeDimension, ScriptBehaviorEntry, SelectionState, WorldDocumentMetadata,
};

impl EditorState {
    pub fn set_project(
        &mut self,
        name: impl Into<String>,
        path: impl Into<String>,
        viewport_status: impl Into<String>,
    ) {
        self.project_name = name.into();
        self.project_path = path.into();
        self.viewport_status = viewport_status.into();
        self.selected_node_id.clear();
        self.selected_asset_id.clear();
        self.asset_browser_folder.clear();
        self.world_document = None;
        self.nodes.clear();
        self.expanded_nodes.clear();
        self.expansion.clear();
        self.node_asset_sources.clear();
        self.saved_nodes.clear();
        self.assets.clear();
        self.saved_assets.clear();
        self.clear_all_asset_import_diagnostics();
        self.script_behaviors.clear();
        self.managed_script_behaviors.clear();
        self.native_script_behaviors.clear();
        self.reference_type_defaults.clear();
        self.reference_owner_layouts.clear();
        self.reference_schema = None;
        self.script_behavior_discovery_error = None;
        self.project_settings_dirty = false;
        self.scripts_dirty = false;
        self.history.clear();
        self.collapsed_sections.clear();
        self.console_entries
            .push(ConsoleEntry::info("Project state refreshed.", "editor"));
    }

    pub fn set_world_document(&mut self, relative_path: impl Into<String>, header: &NodeHeader) {
        self.world_document = Some(WorldDocumentMetadata {
            relative_path: relative_path.into(),
            id: header.id,
            name: header.name.clone(),
            format_version: header.format_version,
            settings: header.settings.clone(),
        });
        self.history.clear();
    }

    pub fn set_nodes(&mut self, nodes: Vec<Node>) {
        *self.nodes = nodes;
        self.saved_nodes = self.nodes.clone();
        self.history.clear();
        self.rebuild_expanded();
        if !self.selected_node_id.is_empty()
            && !self
                .expanded_nodes
                .iter()
                .any(|node| node.id == self.selected_node_id)
        {
            self.selected_node_id.clear();
        }
        self.clear_stale_inspector_lock();
    }

    /// Replace the active world document with a freshly-built empty world whose
    /// single root node has the historical 3D kind, in memory (the editor's "New
    /// World"). The root-kind picker uses [`EditorState::new_world_with_root`].
    pub fn new_world(&mut self, relative_path: impl Into<String>) {
        self.new_world_with_root(relative_path, NodeDimension::D3);
    }

    /// Replace the active world document with a freshly-built empty world whose
    /// single `Root` node has kind `root_dimension`, in memory. Nothing is
    /// written until the world is saved. A general root carries no transform; a
    /// 2D root carries an identity `transform_2d`; a 3D root an identity
    /// `transform_3d`.
    pub fn new_world_with_root(
        &mut self,
        relative_path: impl Into<String>,
        root_dimension: NodeDimension,
    ) {
        let relative_path = relative_path.into();
        let header = NodeHeader {
            id: Uuid::new_v4(),
            name: world_name_from_path(&relative_path),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        };
        let root = NodeData {
            id: Uuid::new_v4(),
            name: "Root".into(),
            order: 0,
            parent: None,
            dimension: Some(root_dimension.as_serialized_key().into()),
            transform_3d: match root_dimension {
                NodeDimension::D3 => Some(TransformData3D::default()),
                NodeDimension::D2 | NodeDimension::General => None,
            },
            transform_2d: match root_dimension {
                NodeDimension::D2 => Some(TransformData2D::default()),
                NodeDimension::D3 | NodeDimension::General => None,
            },
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        };
        self.set_world_document(relative_path, &header);
        self.set_nodes(vec![Node::from_node_data(root)]);
        self.selected_node_id.clear();
        self.selected_node_ids.clear();
        self.inspector_locked_target = None;
    }

    /// Replace the active world document with one loaded from disk (Open World /
    /// switch active world). Clears the selection and undo history. A file of
    /// another node-file version is refused and leaves the open world as it was.
    pub fn load_world_document(
        &mut self,
        relative_path: impl Into<String>,
        node_file: NodeFile,
    ) -> Result<(), NodeError> {
        acacia_node::require_node_format(node_file.header.format_version)?;
        self.set_world_document(relative_path, &node_file.header);
        self.set_nodes(
            node_file
                .nodes
                .into_iter()
                .map(Node::from_node_data)
                .collect(),
        );
        self.selected_node_id.clear();
        self.selected_node_ids.clear();
        self.inspector_locked_target = None;
        Ok(())
    }

    /// Point the active world document at a new project-relative path (Save As).
    /// Keeps the in-memory nodes; the next save writes them to the new path.
    pub fn set_world_document_path(
        &mut self,
        relative_path: impl Into<String>,
    ) -> Result<(), EditorStateError> {
        let relative_path = relative_path.into();
        match &mut self.world_document {
            Some(document) => {
                document.name = world_name_from_path(&relative_path);
                document.relative_path = relative_path;
                Ok(())
            }
            None => Err(EditorStateError::NoWorldDocument),
        }
    }

    pub fn close_world_document(&mut self) {
        self.world_document = None;
        self.nodes.clear();
        self.expanded_nodes.clear();
        self.expansion.clear();
        self.node_asset_sources.clear();
        self.saved_nodes.clear();
        self.selected_node_id.clear();
        self.selected_node_ids.clear();
        self.history.clear();
        self.viewport_status = "No world document loaded.".to_string();
    }

    pub fn set_component_manifest(&mut self, mut manifest: DescriptorManifest) {
        self.drop_missing_icons(manifest.components.iter_mut(), "components");
        self.component_manifest = Some(manifest);
        // Canonical (descriptor-id keyed) component decoding on expanded node
        // instances depends on the manifest, so a manifest arriving after the
        // nodes were set must refresh the expanded view. Identity rebuild
        // (cheap) when no instances are present.
        self.rebuild_expanded();
    }

    /// Replace the cached harvested data-asset type names (manifest order). Set by
    /// the project layer whenever it reloads the asset registry, so the snapshot's
    /// "New Data Asset" type list stays in step with the built schema.
    pub fn set_data_asset_type_names(&mut self, names: Vec<String>) {
        self.data_asset_type_names = names;
    }

    /// Replace the managed (C#) half of the attach list. The native half is
    /// untouched, so rebuilding a project's C# scripts never drops its Rust ones.
    pub fn set_script_behavior_manifest(
        &mut self,
        mut behaviors: Vec<ScriptBehaviorEntry>,
        discovery_error: Option<String>,
    ) {
        self.drop_missing_icons(
            behaviors
                .iter_mut()
                .map(|behavior| &mut behavior.descriptor),
            "scripting",
        );
        self.managed_script_behaviors = behaviors;
        self.script_behavior_discovery_error = discovery_error;
        self.install_script_behaviors();
    }

    /// Replace the native (Rust) half of the attach list, read from the native
    /// behaviour manifest. The mirror of [`Self::set_script_behavior_manifest`]:
    /// the managed half and the C# discovery error are untouched.
    pub fn set_native_script_behaviors(&mut self, mut behaviors: Vec<ScriptBehaviorEntry>) {
        self.drop_missing_icons(
            behaviors
                .iter_mut()
                .map(|behavior| &mut behavior.descriptor),
            "scripting",
        );
        self.native_script_behaviors = behaviors;
        self.install_script_behaviors();
    }

    /// Clear each descriptor icon that names no file in the open project, with
    /// a console warning, so the inspector shows the default icon rather than
    /// a broken one. The descriptor already checked the path's shape; whether
    /// the asset exists is only known here, where the project is.
    fn drop_missing_icons<'a>(
        &mut self,
        descriptors: impl Iterator<Item = &'a mut ComponentDescriptor>,
        source: &str,
    ) {
        let root = std::path::Path::new(&self.project_path);
        for descriptor in descriptors {
            let Some(icon) = &descriptor.icon else {
                continue;
            };
            if acacia_api_desc::EditorIcons::name(icon).is_some()
                || (!self.project_path.is_empty() && root.join(icon).is_file())
            {
                continue;
            }
            self.console_entries.push(ConsoleEntry::warn(
                format!(
                    "{}: icon '{icon}' is not in the project, so the default icon is shown",
                    descriptor.key
                ),
                source,
            ));
            descriptor.icon = None;
        }
    }

    /// Recompute the merged attach list after one half changed.
    ///
    /// Authored script fields are decoded against the behaviours, so the world's
    /// nodes are re-canonicalized in the same step. A normalization failure leaves
    /// no behaviours at all rather than a half-decoded world.
    fn install_script_behaviors(&mut self) {
        match canonicalized_authored_nodes(&self.nodes, &self.project_path) {
            Ok(nodes) => {
                if nodes != *self.nodes {
                    *self.nodes = nodes;
                    self.history.clear();
                }
            }
            Err(error) => {
                let message = format!("Script field normalization failed: {error}");
                self.managed_script_behaviors.clear();
                self.native_script_behaviors.clear();
                self.script_behaviors.clear();
                self.script_behavior_discovery_error = Some(message.clone());
                self.report_error(message, "scripting");
                self.rebuild_expanded();
                return;
            }
        }
        self.script_behaviors = merged_script_behaviors(
            &self.managed_script_behaviors,
            &self.native_script_behaviors,
        );
        self.rebuild_expanded();
    }

    pub fn component_manifest(&self) -> Option<&DescriptorManifest> {
        self.component_manifest.as_ref()
    }

    pub fn project_path(&self) -> &str {
        &self.project_path
    }

    pub fn world_document_path(&self) -> Option<&str> {
        self.world_document
            .as_ref()
            .map(|document| document.relative_path.as_str())
    }

    pub(crate) fn world_document_id(&self) -> Option<Uuid> {
        self.world_document.as_ref().map(|document| document.id)
    }

    pub fn has_unsaved_world_changes(&self) -> bool {
        self.nodes != self.saved_nodes
    }

    pub fn world_document_name(&self) -> Option<&str> {
        self.world_document
            .as_ref()
            .map(|document| document.name.as_str())
    }

    /// Build a standalone [`NodeFile`] from the subtree rooted at `node_id` (the
    /// node plus all its descendants), re-rooted so the root's parent is cleared.
    /// This is the node_asset body: a single-root reusable node asset capturing the
    /// selected object and everything under it. Authoring-only — components and
    /// scripts are carried verbatim; descendant parent links stay within the
    /// subtree. The header gets a fresh id and `name`.
    pub fn subtree_node_file(
        &self,
        node_id: &str,
        name: &str,
    ) -> Result<NodeFile, EditorStateError> {
        if !self.nodes.iter().any(|node| node.id == node_id) {
            return Err(EditorStateError::InvalidNodeId(node_id.to_string()));
        }
        // Collect the subtree ids breadth-first over the flat parent_id graph.
        let mut ids = vec![node_id.to_string()];
        let mut cursor = 0;
        while cursor < ids.len() {
            let parent = ids[cursor].clone();
            for node in self.nodes.iter() {
                if node.parent_id.as_deref() == Some(parent.as_str())
                    && !ids.iter().any(|id| id == &node.id)
                {
                    ids.push(node.id.clone());
                }
            }
            cursor += 1;
        }

        let mut nodes = Vec::with_capacity(ids.len());
        for node in self.nodes.iter() {
            if !ids.iter().any(|id| id == &node.id) {
                continue;
            }
            let mut data = node.to_node_data()?;
            // The chosen root becomes the node_asset's single root.
            if node.id == node_id {
                data.parent = None;
            }
            nodes.push(data);
        }

        Ok(NodeFile {
            header: NodeHeader {
                id: Uuid::new_v4(),
                name: name.to_string(),
                // The extracted node_asset's nodes carry authoritative `dimension`
                // keys, so the node_asset file is `format_version = 1` like every
                // other saved node file.
                format_version: NODE_FILE_FORMAT,
                settings: NodeSettings::default(),
            },
            nodes,
        })
    }

    pub fn to_node_file(&self) -> Result<NodeFile, EditorStateError> {
        let Some(document) = &self.world_document else {
            return Err(EditorStateError::NoWorldDocument);
        };
        self.validate_world_graph()?;

        Ok(NodeFile {
            header: NodeHeader {
                id: document.id,
                name: document.name.clone(),
                // Every node carries an authoritative `dimension` key, so the
                // saved file must declare the strict v1 format.
                format_version: NODE_FILE_FORMAT,
                settings: document.settings.clone(),
            },
            nodes: self
                .nodes
                .iter()
                .map(|node| self.node_data_with_current_script_keys(node))
                .collect::<Result<Vec<_>, _>>()?,
        })
    }

    /// `node` as saved: script fields stored under a former name, in the node's own scripts
    /// or in any instance layer, are written under the field's current name.
    fn node_data_with_current_script_keys(
        &self,
        node: &Node,
    ) -> Result<NodeData, EditorStateError> {
        let mut data = node.to_node_data()?;
        rename_former_script_layer_keys(&mut data, &self.script_behaviors).map_err(|source| {
            EditorStateError::InvalidNodeInstanceOverrides {
                node_id: node.id.clone(),
                source,
            }
        })?;
        Ok(data)
    }

    pub fn set_assets(&mut self, assets: Vec<AssetEntry>) {
        *self.assets = assets;
        self.prune_asset_import_diagnostics();
        self.saved_assets = self.assets.clone();
        self.node_asset_sources.clear();
        self.rebuild_expanded();
        self.history.clear();
        self.clear_stale_asset_selection();
        self.clear_stale_asset_browser_folder();
        self.clear_stale_inspector_lock();
    }

    /// Replace the project asset list WITHOUT clearing the undo/redo history —
    /// the sibling of [`Self::set_assets`] used by the background auto-import
    /// path (Workstream C watcher, C1+C2). A background reimport of a file
    /// edited elsewhere must not nuke the user's in-progress edit history the way
    /// an explicit, user-invoked import does (`set_assets`, which keeps clearing,
    /// stays today's accepted behavior for manual imports). Rebuilds exactly the
    /// same derived state as `set_assets` — replaces the list, resnapshots
    /// `saved_assets` (a background reimport is already persisted to disk, so the
    /// registry is not dirty), and drops any now-stale asset selection, browser
    /// folder, and inspector lock — only the `history.clear()` is omitted.
    ///
    /// Safety of preserving history across a reimport: the undo entries that
    /// matter carry by-value snapshots and never read the live asset list.
    /// `World` (node) commands restore authored node/document state independent
    /// of `assets`; a node that references a reimported asset keeps the same
    /// deterministic asset id, so the reference still resolves (a vanished asset
    /// merely dangles — an already-tolerated, lazily-resolved state, never a
    /// panic). `Assets` commands snapshot the list view, so undoing a
    /// pre-reimport asset edit restores the older in-memory list; that is
    /// in-memory only and self-heals — the on-disk registry stays authoritative
    /// and the next registry reload re-syncs. No unsafe (crashing or
    /// disk-corrupting) case exists, so no special handling is needed here.
    pub fn set_assets_preserving_history(&mut self, assets: Vec<AssetEntry>) {
        *self.assets = assets;
        self.prune_asset_import_diagnostics();
        self.saved_assets = self.assets.clone();
        self.node_asset_sources.clear();
        self.rebuild_expanded();
        self.clear_stale_asset_selection();
        self.clear_stale_asset_browser_folder();
        self.clear_stale_inspector_lock();
    }

    pub fn set_assets_dirty(&mut self, assets: Vec<AssetEntry>) {
        let _ = self.replace_assets_undoable("Update assets", assets);
    }

    pub fn replace_assets_undoable(
        &mut self,
        label: impl Into<String>,
        assets: Vec<AssetEntry>,
    ) -> Option<crate::EditorTransactionId> {
        if *self.assets == assets {
            return None;
        }

        let transaction_id = crate::EditorTransactionId::new();
        self.record_asset_state_in_transaction(transaction_id, label.into(), assets);
        Some(transaction_id)
    }

    /// Record an asset filesystem mutation even when reimporting it leaves the
    /// registry-derived [`AssetEntry`] rows unchanged. File bytes still need an
    /// engine-history command so the filesystem journal can undo them.
    pub fn record_asset_filesystem_edit(
        &mut self,
        label: impl Into<String>,
        assets: Vec<AssetEntry>,
    ) -> crate::EditorTransactionId {
        let transaction_id = crate::EditorTransactionId::new();
        self.record_asset_filesystem_edit_in_transaction(transaction_id, label, assets);
        transaction_id
    }

    /// Transaction-aware form used when a higher-level authoring session owns
    /// the id for the whole edit gesture.
    pub fn record_asset_filesystem_edit_in_transaction(
        &mut self,
        transaction_id: crate::EditorTransactionId,
        label: impl Into<String>,
        assets: Vec<AssetEntry>,
    ) {
        self.record_asset_state_in_transaction(transaction_id, label.into(), assets);
    }

    fn record_asset_state_in_transaction(
        &mut self,
        transaction_id: crate::EditorTransactionId,
        label: String,
        assets: Vec<AssetEntry>,
    ) {
        let mut after = self.current_asset_state();
        *after.assets = assets;
        if !after.selection.asset_id.is_empty()
            && !after
                .assets
                .iter()
                .any(|asset| asset.id == after.selection.asset_id)
        {
            after.selection = SelectionState::empty();
            after.viewport_status = "Asset selection cleared.".to_string();
        }

        self.execute_command(EditorCommand::Assets {
            transaction_id,
            label,
            before: self.current_asset_state(),
            after,
        });
    }

    /// Record a project-settings file edit in the command history so undo/redo
    /// reach the service's settings journal in order. The file bytes were already
    /// written by the caller; this stamps a transaction id and display label into
    /// history. The command has no in-memory state to apply, so
    /// `execute_command`'s redo is a no-op.
    pub fn record_settings_edit(&mut self, label: impl Into<String>) -> crate::EditorTransactionId {
        let transaction_id = crate::EditorTransactionId::new();
        self.record_settings_edit_in_transaction(transaction_id, label);
        transaction_id
    }

    pub fn record_settings_edit_in_transaction(
        &mut self,
        transaction_id: crate::EditorTransactionId,
        label: impl Into<String>,
    ) {
        self.execute_command(EditorCommand::Settings {
            transaction_id,
            label: label.into(),
        });
    }

    pub fn mark_assets_saved(&mut self) {
        self.saved_assets = self.assets.clone();
    }

    pub fn mark_project_settings_dirty(&mut self) {
        self.project_settings_dirty = true;
    }

    pub fn mark_project_settings_saved(&mut self) {
        self.project_settings_dirty = false;
    }

    pub fn mark_scripts_dirty(&mut self) {
        self.scripts_dirty = true;
    }

    pub fn mark_scripts_saved(&mut self) {
        self.scripts_dirty = false;
    }
}

/// Derive a world's display name from its project-relative path: the file stem
/// (last path segment with any `.acacia` extension stripped).
fn world_name_from_path(path: &str) -> String {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    file.strip_suffix(".acacia").unwrap_or(file).to_string()
}
