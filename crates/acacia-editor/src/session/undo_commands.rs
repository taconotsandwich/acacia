use super::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};

impl EditorSession {
    pub(crate) fn clear_undo_history(&mut self) -> EditorCommandResult {
        if let Some(refused) = self.refuse_history_inside_operation_scope("Clear") {
            return refused;
        }
        self.workspace.state.clear_undo_history();
        self.workspace.clear_operation_history();
        EditorCommandResult::succeeded(
            "Cleared undo and redo.",
            "history",
            vec![EditorRefreshHint::History],
        )
    }

    pub(crate) fn detached_edit_state(&self) -> Self {
        Self::from_state(self.workspace.state.clone())
    }

    pub(crate) fn record_applied_world_edit(
        &mut self,
        label: &str,
        previous: &Self,
        verified: &Self,
    ) -> EditorCommandResult {
        if !self
            .workspace
            .state
            .same_world_nodes(&verified.workspace.state)
        {
            return EditorCommandResult::failed(
                "Record requires an already-applied edit: its redo must reproduce the current world.",
                "history",
                EditorCommandErrorKind::Validation,
                Vec::new(),
            );
        }
        self.workspace
            .state
            .record_applied_world_edit(label, &previous.workspace.state);
        EditorCommandResult::succeeded(
            format!("Recorded {label}."),
            "history",
            vec![EditorRefreshHint::History],
        )
    }
}
