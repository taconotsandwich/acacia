use super::{EditorCommandResult, EditorRefreshHint, EditorService};

impl EditorService {
    pub fn select_node(&mut self, id: &str) -> EditorCommandResult {
        self.state.select_node(id);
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
        self.state.select_nodes(ids);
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
        self.state.select_asset(id);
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
        self.state.select_project_settings();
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
        self.state.set_asset_browser_folder(folder);
        EditorCommandResult::succeeded(
            "Asset browser folder updated.",
            "editor",
            vec![EditorRefreshHint::Assets],
        )
    }

    pub fn clear_selection(&mut self) -> EditorCommandResult {
        self.state.clear_selection();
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
}
