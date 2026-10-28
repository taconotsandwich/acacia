use super::{EditorCommandResult, EditorRefreshHint, EditorSession};

impl EditorSession {
    pub fn inspector_target_id(&self) -> String {
        self.workspace.state.inspector_target_id()
    }

    /// The selected world nodes; the first is the active one.
    pub fn selected_node_ids(&self) -> &[String] {
        self.workspace.state.selected_node_ids()
    }

    pub fn select_node(&mut self, id: &str) -> EditorCommandResult {
        if !self.select_running_nodes(&[id.to_owned()]) {
            self.workspace.state.select_node(id);
        }
        self.reconcile_presentation_selection();
        #[cfg(feature = "editor-package-acacia-graph")]
        self.clear_graph_session();
        EditorCommandResult::succeeded(
            "Node selection updated.",
            "editor",
            vec![
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    /// Select multiple nodes at once (the first becomes the active node).
    pub fn select_nodes(&mut self, ids: &[String]) -> EditorCommandResult {
        if !self.select_running_nodes(ids) {
            self.workspace.state.select_nodes(ids);
        }
        self.reconcile_presentation_selection();
        #[cfg(feature = "editor-package-acacia-graph")]
        self.clear_graph_session();
        EditorCommandResult::succeeded(
            "Node selection updated.",
            "editor",
            vec![
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    pub fn select_asset(&mut self, id: &str) -> EditorCommandResult {
        self.workspace.state.select_asset(id);
        self.reconcile_presentation_selection();
        #[cfg(feature = "editor-package-acacia-graph")]
        if let Err(error) = self.sync_graph_for_selected_asset(id) {
            return self.report_graph_selection_error(error);
        }
        EditorCommandResult::succeeded(
            "Asset selection updated.",
            "editor",
            vec![
                EditorRefreshHint::Assets,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    /// Switch the Inspector to the project-settings target so it renders the
    /// schema-driven settings sections instead of a node or asset. The shell
    /// invokes this from a "Project Settings" entry; selecting a node or asset
    /// afterwards restores the normal inspector.
    pub fn select_project_settings(&mut self) -> EditorCommandResult {
        self.workspace.state.select_project_settings();
        self.reconcile_presentation_selection();
        #[cfg(feature = "editor-package-acacia-graph")]
        self.clear_graph_session();
        EditorCommandResult::succeeded(
            "Project settings selected.",
            "editor",
            vec![
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    pub fn set_asset_browser_folder(&mut self, folder: &str) -> EditorCommandResult {
        self.workspace.state.set_asset_browser_folder(folder);
        EditorCommandResult::succeeded(
            "Asset browser folder updated.",
            "editor",
            vec![EditorRefreshHint::Assets],
        )
    }

    pub fn clear_selection(&mut self) -> EditorCommandResult {
        self.workspace.state.clear_selection();
        self.reconcile_presentation_selection();
        #[cfg(feature = "editor-package-acacia-graph")]
        self.clear_graph_session();
        EditorCommandResult::succeeded(
            "Selection cleared.",
            "editor",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Assets,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    pub fn select_asset_structure_row(&mut self, id: &str) -> EditorCommandResult {
        let snapshot = self.snapshot();
        let structure =
            crate::presentation::asset_structure::AssetStructurePanel::from_snapshot(&snapshot);
        if structure.asset_id.is_empty()
            || (!id.is_empty() && !structure.rows.iter().any(|row| row.id == id))
        {
            return EditorCommandResult::failed(
                "Asset structure row no longer exists.",
                "editor",
                super::EditorCommandErrorKind::Validation,
                vec![EditorRefreshHint::Inspector],
            );
        }
        self.presentation.select_structure(&structure.asset_id, id);
        #[cfg(feature = "editor-package-acacia-ui")]
        if structure.kind == crate::presentation::asset_structure::AssetStructureKind::UiDocument {
            self.presentation.select_ui_element(&structure.asset_id, id);
        }
        EditorCommandResult::succeeded(
            "Asset structure selection updated.",
            "editor",
            vec![EditorRefreshHint::Inspector],
        )
    }

    /// Select `ids` when one of them is a node only the running game holds,
    /// and say whether it did.
    fn select_running_nodes(&mut self, ids: &[String]) -> bool {
        self.play_world_nodes()
            .is_some_and(|running| self.workspace.state.select_running_nodes(ids, &running))
    }

    pub(super) fn reconcile_presentation_selection(&mut self) {
        self.presentation
            .reconcile_selection(&self.workspace.state.snapshot());
    }

    #[cfg(feature = "editor-package-acacia-graph")]
    fn report_graph_selection_error(
        &mut self,
        error: crate::graph_authoring::GraphAuthoringError,
    ) -> EditorCommandResult {
        let message = format!("Asset selected, but Graph open failed: {error}");
        self.workspace.state.report_error(&message, "graph");
        EditorCommandResult::failed(
            message,
            "graph",
            super::EditorCommandErrorKind::Asset,
            vec![
                EditorRefreshHint::Assets,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }
}
