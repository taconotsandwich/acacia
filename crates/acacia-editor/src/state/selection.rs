use std::collections::HashSet;

use acacia_api_desc::DescriptorKey;

use super::tool::{BuiltinTool, ToolEntry, ToolIcon, ToolId};
use super::{AssetEntry, ConsoleEntry, EditorCommand, EditorState, Node, SelectionState};

/// Failure activating an editor tool.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ToolActivationError {
    #[error("Unknown editor tool {id}")]
    UnknownTool { id: String },
    #[error("Editor tool '{id}' needs a selected node with {target}")]
    MissingComponentTarget { id: String, target: String },
}

impl EditorState {
    pub(super) fn current_selection(&self) -> SelectionState {
        if !self.selected_node_id.is_empty() {
            return SelectionState {
                node_ids: self.selected_node_ids.clone(),
                ..SelectionState::node(self.selected_node_id.clone())
            };
        }

        if !self.selected_asset_id.is_empty() {
            return SelectionState::asset(self.selected_asset_id.clone());
        }

        SelectionState::empty()
    }

    pub(super) fn inspector_target(&self) -> SelectionState {
        self.validated_inspector_lock()
            .unwrap_or_else(|| self.current_selection())
    }

    /// The asset the Inspector shows, when it shows an asset and not a node
    /// or the project settings.
    pub fn inspector_asset_id(&self) -> Option<String> {
        if self.project_settings_target {
            return None;
        }
        let target = self.inspector_target();
        (target.node_id.is_empty() && !target.asset_id.is_empty()).then_some(target.asset_id)
    }

    pub(super) fn validated_inspector_lock(&self) -> Option<SelectionState> {
        self.inspector_locked_target
            .as_ref()
            .filter(|target| self.target_exists(target))
            .cloned()
    }

    pub(super) fn clear_stale_inspector_lock(&mut self) {
        if self
            .inspector_locked_target
            .as_ref()
            .is_some_and(|target| !self.target_exists(target))
        {
            self.inspector_locked_target = None;
        }
    }

    fn target_exists(&self, target: &SelectionState) -> bool {
        if !target.node_id.is_empty() {
            return self.holds_node(&target.node_id);
        }
        if !target.asset_id.is_empty() {
            return self.assets.iter().any(|asset| asset.id == target.asset_id);
        }
        false
    }

    /// Whether `id` names a node of the authored world, or one only the
    /// running game holds that a selection named.
    fn holds_node(&self, id: &str) -> bool {
        self.expanded_nodes.iter().any(|node| node.id == id) || self.running_node_ids.contains(id)
    }

    pub(super) fn apply_selection_state(&mut self, selection: &SelectionState, viewport_status: &str) {
        if !selection.node_id.is_empty() && !self.holds_node(&selection.node_id) {
            self.selected_node_id.clear();
            self.selected_node_ids.clear();
            self.selected_asset_id.clear();
            self.viewport_status = "Selection target no longer exists.".to_string();
            self.console_entries
                .push(ConsoleEntry::warn("Selection target no longer exists.", "history"));
            return;
        }

        if !selection.asset_id.is_empty() && !self.assets.iter().any(|asset| asset.id == selection.asset_id) {
            self.selected_node_id.clear();
            self.selected_node_ids.clear();
            self.selected_asset_id.clear();
            self.viewport_status = "Selection target no longer exists.".to_string();
            self.console_entries
                .push(ConsoleEntry::warn("Selection target no longer exists.", "history"));
            return;
        }

        // Applying any concrete node/asset selection restores the normal
        // inspector, leaving the project-settings target mode.
        if !selection.node_id.is_empty() || !selection.asset_id.is_empty() {
            self.project_settings_target = false;
        }

        self.selected_node_id = selection.node_id.clone();
        self.selected_asset_id = selection.asset_id.clone();
        self.selected_node_ids = selection
            .node_ids
            .iter()
            .filter(|id| self.holds_node(id))
            .cloned()
            .collect();
        self.viewport_status = viewport_status.to_string();
    }

    pub(super) fn clear_stale_asset_selection(&mut self) {
        if !self.selected_asset_id.is_empty() && !self.assets.iter().any(|asset| asset.id == self.selected_asset_id) {
            self.selected_asset_id.clear();
            self.viewport_status = if self.selected_node_id.is_empty() {
                "Asset selection cleared.".to_string()
            } else {
                self.viewport_status.clone()
            };
        }
    }

    /// The folder the Assets panel shows; empty for the project's root.
    pub(crate) fn asset_browser_folder(&self) -> &str {
        &self.asset_browser_folder
    }

    /// Scope the asset browser to `folder`. This is plain view-navigation state
    /// (not undoable): it only changes which folder/assets the panel displays.
    pub fn set_asset_browser_folder(&mut self, folder: &str) {
        self.asset_browser_folder = crate::asset_tree::normalize_folder_arg(folder);
    }

    /// Drop the current browser folder if it no longer exists after an asset
    /// set change, falling back to the root.
    pub(super) fn clear_stale_asset_browser_folder(&mut self) {
        if self.asset_browser_folder.is_empty() {
            return;
        }
        if !crate::asset_tree::folder_exists(&self.assets, &self.asset_browser_folder) {
            self.asset_browser_folder.clear();
        }
    }

    pub fn select_node(&mut self, id: &str) {
        let Some(node) = self.expanded_nodes.iter().find(|node| node.id == id) else {
            self.console_entries
                .push(ConsoleEntry::warn("Node selection no longer exists.", "editor"));
            return;
        };

        let after = SelectionState::node(node.id.clone());
        self.record_node_selection(after, node.name.clone());
    }

    fn record_node_selection(&mut self, after: SelectionState, name: String) {
        let before = self.current_selection();
        if before == after && !self.project_settings_target {
            return;
        }

        self.execute_command(EditorCommand::Selection {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Select node {name}"),
            before,
            before_status: self.viewport_status.clone(),
            after,
            after_status: format!("Selected node: {name}"),
        });
    }

    /// Select multiple nodes at once. The first becomes the active node (drives
    /// the inspector + undo); the full set is tracked for multi-node operations
    /// and hierarchy highlighting. Unknown ids are dropped; an empty result
    /// clears the selection.
    pub fn select_nodes(&mut self, ids: &[String]) {
        let nodes: Vec<&Node> = ids
            .iter()
            .filter_map(|id| self.expanded_nodes.iter().find(|node| &node.id == id))
            .collect();
        let Some(active) = nodes.first() else {
            self.clear_selection();
            return;
        };
        let after = SelectionState {
            node_ids: nodes.iter().map(|node| node.id.clone()).collect(),
            ..SelectionState::node(active.id.clone())
        };
        self.record_node_selection(after, active.name.clone());
    }

    /// Select `ids` when one of them is a node of `running`, the running
    /// world, that the authored world lacks, and say whether it did. The
    /// first id either world holds becomes the active node. The history
    /// records selections in the authored world alone, so this one is not
    /// recorded.
    pub(crate) fn select_running_nodes(&mut self, ids: &[String], running: &[Node]) -> bool {
        let authored = |id: &str| self.expanded_nodes.iter().any(|node| node.id == id);
        let held = |id: &str| running.iter().any(|node| node.id == id);
        if !ids.iter().any(|id| !authored(id) && held(id)) {
            return false;
        }
        self.set_running_node_selection(ids, running);
        true
    }

    pub(crate) fn set_running_node_selection(&mut self, ids: &[String], running: &[Node]) {
        let authored = |id: &str| self.expanded_nodes.iter().any(|node| node.id == id);
        let held = |id: &str| running.iter().any(|node| node.id == id);
        let valid: Vec<String> = ids.iter().filter(|id| authored(id) || held(id)).cloned().collect();
        self.running_node_ids
            .extend(valid.iter().filter(|id| !authored(id)).cloned());
        let active = valid.first().cloned().unwrap_or_default();
        let name = running
            .iter()
            .chain(self.expanded_nodes.iter())
            .find(|node| node.id == active)
            .map(|node| node.name.clone())
            .unwrap_or_default();
        self.project_settings_target = false;
        self.selected_asset_id.clear();
        self.selected_node_id = active;
        self.selected_node_ids = valid;
        self.viewport_status = if self.selected_node_id.is_empty() {
            "Selection cleared.".to_string()
        } else {
            format!("Selected node: {name}")
        };
        if self
            .inspector_locked_target
            .as_ref()
            .is_some_and(|target| !target.node_id.is_empty() && !running.iter().any(|node| node.id == target.node_id))
        {
            self.inspector_locked_target = None;
        }
    }

    /// Forget the nodes only the running game held, once Play ends: they
    /// leave the selection, the Inspector lock and the selections the
    /// history restores.
    pub(crate) fn forget_running_nodes(&mut self) {
        self.history.forget_nodes(&self.running_node_ids);
        self.running_node_ids.clear();
        self.clear_stale_inspector_lock();
        self.keep_selected(self.selected_in(&self.expanded_nodes));
    }

    /// Whether the selection or the Inspector lock names a node.
    pub(crate) fn targets_node(&self) -> bool {
        let locked = self.inspector_locked_target.as_ref();
        !self.selected_node_id.is_empty() || locked.is_some_and(|target| !target.node_id.is_empty())
    }

    /// Forget the nodes `world`, the running world the panels show from now
    /// on, does not hold: they leave the selection, the Inspector lock and,
    /// when only a running game held them, the selections the history
    /// restores.
    pub(crate) fn keep_selection_in(&mut self, world: &[Node]) {
        let held: HashSet<&str> = world.iter().map(|node| node.id.as_str()).collect();
        let is_gone = |id: &str| !held.contains(id);
        let gone = self.running_node_ids.iter().filter(|id| is_gone(id)).cloned().collect();
        self.history.forget_nodes(&gone);
        self.running_node_ids.retain(|id| !gone.contains(id));
        self.inspector_locked_target
            .take_if(|target| !target.node_id.is_empty() && is_gone(&target.node_id));
        self.keep_selected(self.selected_in(world));
    }

    /// The selected nodes `world` holds, in their order.
    fn selected_in(&self, world: &[Node]) -> Vec<String> {
        let held = |id: &&String| world.iter().any(|node| node.id == **id);
        self.selected_node_ids.iter().filter(held).cloned().collect()
    }

    /// Leave `kept` of the selected nodes selected, the first of them as the
    /// active one once a node left the selection.
    fn keep_selected(&mut self, kept: Vec<String>) {
        if kept.len() == self.selected_node_ids.len() {
            return;
        }
        self.selected_node_id = kept.first().cloned().unwrap_or_default();
        self.selected_node_ids = kept;
        if self.selected_node_id.is_empty() {
            self.viewport_status = "Selection cleared.".to_string();
        }
    }

    /// The current multi-selection set (the active node is its primary).
    pub fn selected_node_ids(&self) -> &[String] {
        &self.selected_node_ids
    }

    /// The active node of the selection; empty when no node is selected.
    pub fn selected_node_id(&self) -> &str {
        &self.selected_node_id
    }

    /// The node a viewport click on `picked` selects: the nearest of `picked`
    /// and its ancestors that a script or component marks as a selection
    /// base, so a click on a part selects the whole object. Once that base or
    /// a node between it and `picked` is selected, the click selects `picked`
    /// itself, so a second click reaches the part. With no base above it,
    /// `picked` selects itself.
    pub fn viewport_pick_target(&self, picked: &str) -> String {
        let mut chain = Vec::new();
        let mut next = Some(picked);
        while let Some(id) = next {
            let Some(node) = self.expanded_nodes.iter().find(|node| node.id == id) else {
                break;
            };
            chain.push(id);
            if self.is_selection_base(node) {
                let reached = chain
                    .iter()
                    .any(|id| self.selected_node_ids.iter().any(|selected| selected == id));
                return if reached { picked } else { id }.to_owned();
            }
            if chain.len() > self.expanded_nodes.len() {
                break;
            }
            next = node.parent_id.as_deref();
        }
        picked.to_owned()
    }

    fn is_selection_base(&self, node: &Node) -> bool {
        node.scripts.keys().any(|key| {
            self.find_script_behavior(key)
                .is_some_and(|behavior| behavior.descriptor.selection_base)
        }) || node.components.keys().any(|key| {
            self.find_component_descriptor(key)
                .is_some_and(|descriptor| descriptor.selection_base)
        })
    }

    /// The active world node selection, resolved against the expanded world
    /// tree. Returns `None` when the selection is empty or stale.
    pub fn selected_node(&self) -> Option<&Node> {
        if self.selected_node_id.is_empty() {
            return None;
        }
        self.expanded_nodes.iter().find(|node| node.id == self.selected_node_id)
    }

    /// Current project assets as shown by the Assets panel.
    pub fn assets(&self) -> &[AssetEntry] {
        &self.assets
    }

    /// A number that differs after any change to [`Self::assets`].
    pub(crate) fn assets_revision(&self) -> u64 {
        self.assets.revision()
    }

    pub fn set_inspector_locked(&mut self, locked: bool) {
        if !locked {
            self.inspector_locked_target = None;
            return;
        }
        let target = self.current_selection();
        if target == SelectionState::empty() {
            return;
        }
        self.inspector_locked_target = Some(target);
        self.clear_stale_inspector_lock();
    }

    pub fn inspector_locked(&self) -> bool {
        self.validated_inspector_lock().is_some()
    }

    pub fn set_inspector_debug(&mut self, debug: bool) {
        self.inspector_debug = debug;
    }

    pub fn inspector_debug(&self) -> bool {
        self.inspector_debug
    }

    /// The selected asset's id; empty when no asset is selected.
    pub fn selected_asset_id(&self) -> &str {
        &self.selected_asset_id
    }

    /// The asset entry for the active asset selection, or `None` when no asset is
    /// selected (or the selected id no longer resolves).
    pub fn selected_asset(&self) -> Option<&AssetEntry> {
        if self.selected_asset_id.is_empty() {
            return None;
        }
        self.assets.iter().find(|asset| asset.id == self.selected_asset_id)
    }

    pub fn select_asset(&mut self, id: &str) {
        let Some(asset) = self.assets.iter().find(|asset| asset.id == id) else {
            self.console_entries
                .push(ConsoleEntry::warn("Asset selection no longer exists.", "editor"));
            return;
        };

        let before = self.current_selection();
        let after = SelectionState::asset(asset.id.clone());
        if before == after && !self.project_settings_target {
            return;
        }

        self.execute_command(EditorCommand::Selection {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Select asset {}", asset.name),
            before,
            before_status: self.viewport_status.clone(),
            after,
            after_status: format!("Selected asset: {}", asset.name),
        });
    }

    /// Install the settings schemas the inspector renders when the
    /// project-settings target is active. Called once by the shell at
    /// construction; each category becomes one inspector section.
    pub fn set_settings_categories(&mut self, categories: Vec<crate::settings_fields::SettingsCategory>) {
        self.settings_categories = categories;
    }

    /// The injected settings categories (one per registered settings provider).
    pub fn settings_categories(&self) -> &[crate::settings_fields::SettingsCategory] {
        &self.settings_categories
    }

    /// Switch the Inspector to the project-settings target. This is a view-mode
    /// toggle (not undoable, like inspector lock): it clears any node/asset
    /// selection so the inspector shows the schema-driven settings sections, and
    /// survives a refresh until a concrete node/asset is selected.
    pub fn select_project_settings(&mut self) {
        self.project_settings_target = true;
        self.selected_node_id.clear();
        self.selected_node_ids.clear();
        self.selected_asset_id.clear();
        self.inspector_locked_target = None;
        self.viewport_status = "Selected project settings.".to_string();
        self.console_entries
            .push(ConsoleEntry::info("Selected project settings.", "editor"));
    }

    /// Whether the Inspector is currently targeting the project settings.
    pub fn project_settings_target(&self) -> bool {
        self.project_settings_target
    }

    pub fn clear_selection(&mut self) {
        let before = self.current_selection();
        if before == SelectionState::empty() {
            return;
        }

        self.execute_command(EditorCommand::Selection {
            transaction_id: crate::EditorTransactionId::new(),
            label: "Clear selection".to_string(),
            before,
            before_status: self.viewport_status.clone(),
            after: SelectionState::empty(),
            after_status: "Selection cleared.".to_string(),
        });
    }

    /// Activate the tool `id` names. An id the tool set does not have, or a
    /// tool whose component target no selected node holds, is a console
    /// warning and changes nothing; the error is that warning.
    pub fn activate_tool(&mut self, id: &str) -> Result<(), ToolActivationError> {
        let Some(tool) = self.tools.get(id).cloned() else {
            let error = ToolActivationError::UnknownTool { id: id.to_owned() };
            self.refuse_tool(error.to_string());
            return Err(error);
        };
        if let Some(target) = &tool.component_target
            && !self.selection_holds(target)
        {
            let error = ToolActivationError::MissingComponentTarget {
                id: id.to_owned(),
                target: target.clone(),
            };
            self.refuse_tool(error.to_string());
            return Err(error);
        }

        if self.active_tool == tool.id {
            return Ok(());
        }

        self.execute_command(EditorCommand::Tool {
            transaction_id: crate::EditorTransactionId::new(),
            before: self.active_tool.clone(),
            after: tool.id,
            label: format!("Set tool {}", tool.display_name),
        });
        Ok(())
    }

    pub fn active_tool(&self) -> &ToolId {
        &self.active_tool
    }

    /// Make Select active when a declared tool is, without an undo step, as
    /// Escape or the viewport losing focus does. Returns whether the active
    /// tool changed.
    pub fn deactivate_declared_tool(&mut self) -> bool {
        if self.active_tool.builtin().is_some() {
            return false;
        }
        self.active_tool = BuiltinTool::Select.into();
        true
    }

    /// Make Select active when the active tool's component target is no
    /// longer held by a selected node. Returns whether the active tool changed.
    pub fn settle_declared_tool(&mut self) -> bool {
        let Some(target) = self
            .tools
            .get(self.active_tool.as_str())
            .and_then(|tool| tool.component_target.clone())
        else {
            return false;
        };
        if self.selection_holds(&target) {
            return false;
        }
        self.console_entries.push(ConsoleEntry::info(
            format!(
                "Editor tool '{}' needs a selected node with {target}, so Select is active",
                self.active_tool.as_str()
            ),
            "toolbar",
        ));
        self.deactivate_declared_tool()
    }

    fn refuse_tool(&mut self, message: String) -> String {
        self.console_entries
            .push(ConsoleEntry::warn(message.clone(), "toolbar"));
        message
    }

    /// Whether a selected node holds the component or script `key` names.
    pub(super) fn selection_holds(&self, key: &str) -> bool {
        let Ok(key) = DescriptorKey::new(key) else {
            return false;
        };
        self.selected_node_ids.iter().any(|id| {
            self.expanded_nodes
                .iter()
                .find(|node| node.id == *id)
                .is_some_and(|node| self.node_holds(node, &key))
        })
    }

    /// Replace the tools plugins declare. Each refusal is a console warning:
    /// a tool reusing a built-in or an earlier id is left out, an icon the
    /// project does not have shows the default icon, and an active tool the
    /// set loses gives way to Select.
    pub fn replace_declared_tools(&mut self, declared: Vec<ToolEntry>) {
        let root = std::path::Path::new(&self.project_path);
        let mut warnings = Vec::new();
        let mut checked = Vec::with_capacity(declared.len());
        for mut entry in declared {
            if let ToolIcon::Asset(icon) = &entry.icon
                && (self.project_path.is_empty() || !root.join(icon).is_file())
            {
                warnings.push(format!(
                        "Editor tool '{}': icon '{icon}' is not in the project or a package editor it runs, so the default icon is shown",
                        entry.id.as_str()
                    ));
                entry.icon = ToolIcon::Default;
            }
            checked.push(entry);
        }
        for entry in self.tools.replace_declared(checked) {
            warnings.push(format!(
                "Editor tool '{}' is left out: a built-in tool or an earlier declared tool has that id",
                entry.id.as_str()
            ));
        }
        self.console_entries.extend(
            warnings
                .into_iter()
                .map(|message| ConsoleEntry::warn(message, "editor extensions")),
        );
        let active = self.tools.known(&self.active_tool);
        if active != self.active_tool {
            self.console_entries.push(ConsoleEntry::info(
                format!(
                    "Editor tool '{}' is no longer declared, so Select is active",
                    self.active_tool.as_str()
                ),
                "editor extensions",
            ));
            self.active_tool = active;
        }
    }
}
