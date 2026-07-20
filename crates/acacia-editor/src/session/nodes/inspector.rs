use crate::session::{EditorCommandResult, EditorRefreshHint, EditorSession};

impl EditorSession {
    /// Toggle an inspector section's collapsed state. Pure UI state: returns an
    /// Inspector-only refresh and is never pushed to the undo history.
    pub fn toggle_section_fold(&mut self, fold_key: &str) -> EditorCommandResult {
        self.workspace.state.toggle_section_fold(fold_key);
        EditorCommandResult::succeeded(
            String::new(),
            "inspector",
            vec![EditorRefreshHint::Inspector],
        )
    }

    /// Collapse or expand all inspector sections of the selected node.
    pub fn set_all_sections_folded(&mut self, collapsed: bool) -> EditorCommandResult {
        self.workspace.state.set_all_sections_folded(collapsed);
        EditorCommandResult::succeeded(
            String::new(),
            "inspector",
            vec![EditorRefreshHint::Inspector],
        )
    }

    pub fn set_inspector_locked(&mut self, locked: bool) -> EditorCommandResult {
        self.workspace.state.set_inspector_locked(locked);
        EditorCommandResult::succeeded(
            String::new(),
            "inspector",
            vec![EditorRefreshHint::Inspector],
        )
    }

    pub fn set_inspector_debug(&mut self, debug: bool) -> EditorCommandResult {
        self.workspace.state.set_inspector_debug(debug);
        EditorCommandResult::succeeded(
            String::new(),
            "inspector",
            vec![EditorRefreshHint::Inspector],
        )
    }
}
