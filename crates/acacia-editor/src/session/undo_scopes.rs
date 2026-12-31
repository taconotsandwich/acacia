use super::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::state::{AbortableOperationScope, ConsoleEntry};

impl EditorSession {
    /// Open an undo operation scope and return its id. Every journaled edit
    /// until the matching [`Self::end_operation_scope`] lands in one undo step
    /// under `label`. Scopes nest: only the outermost one makes the step, and
    /// a scope that records nothing makes none.
    pub fn begin_operation_scope(&mut self, label: &str) -> u64 {
        self.workspace.state.begin_operation_scope(label)
    }

    /// Open an undo operation scope that can either commit via
    /// [`Self::end_abortable_operation_scope`] or roll back every edit recorded
    /// inside it via [`Self::abort_operation_scope`].
    pub fn begin_abortable_operation_scope(&mut self, label: &str) -> AbortableOperationScope {
        self.workspace.state.begin_abortable_operation_scope(label)
    }

    /// Commit `scope` through [`Self::end_operation_scope`], recording one undo
    /// step when edits occurred and none when none did.
    pub fn end_abortable_operation_scope(&mut self, scope: AbortableOperationScope) -> EditorCommandResult {
        self.end_operation_scope(scope.id)
    }

    /// Roll back every edit recorded inside `scope` (including any nested scopes
    /// opened inside it), leaving no undo or redo step.
    pub fn abort_operation_scope(&mut self, scope: AbortableOperationScope) -> EditorCommandResult {
        self.workspace.fold_inner_scopes_into(scope.id);
        let transaction_ids = match self.workspace.state.abort_operation_scope(scope) {
            Ok(ids) => ids,
            Err(error) => {
                return EditorCommandResult::failed(
                    error.to_string(),
                    "history",
                    EditorCommandErrorKind::State,
                    Vec::new(),
                );
            }
        };
        self.finish_abort_operation_scope(&transaction_ids)
    }

    /// Abort the innermost open scope `id`, rolling back every edit recorded
    /// inside it without creating an undo or redo step. Fails with the same
    /// error shape as [`Self::end_operation_scope`] when `id` is not open or
    /// is not the innermost open scope.
    pub fn abort_operation_scope_id(&mut self, id: u64) -> EditorCommandResult {
        let transaction_ids = match self.workspace.state.abort_operation_scope_id(id) {
            Ok(ids) => ids,
            Err(error) => {
                return EditorCommandResult::failed(
                    error.to_string(),
                    "history",
                    EditorCommandErrorKind::State,
                    Vec::new(),
                );
            }
        };
        self.finish_abort_operation_scope(&transaction_ids)
    }

    fn finish_abort_operation_scope(&mut self, transaction_ids: &[crate::EditorTransactionId]) -> EditorCommandResult {
        if self.workspace.state.operation_scope_depth() == 0 {
            self.workspace.finish_outermost_scope();
        }
        if transaction_ids.is_empty() {
            return EditorCommandResult::succeeded(
                "Aborted empty undo operation scope.",
                "history",
                vec![EditorRefreshHint::History],
            );
        }
        let replays = match self.workspace.abort_operation(transaction_ids) {
            Ok(replays) => replays,
            Err(err) => return self.report_project_error("Abort scope failed", "history", err),
        };
        if let Err(err) = self.extensions.custom_operations_mut().abort(transaction_ids) {
            return self.report_history_failure("Abort scope failed", &err);
        }
        for replay in &replays {
            self.previews_history_replayed(Some(replay));
        }
        self.reconcile_presentation_selection();
        let mut hints = vec![
            EditorRefreshHint::World,
            EditorRefreshHint::Inspector,
            EditorRefreshHint::History,
        ];
        if !replays.is_empty() {
            hints.push(EditorRefreshHint::Assets);
        }
        EditorCommandResult::succeeded("Undo operation scope aborted.", "history", hints)
    }

    /// End scope `id`. It fails when `id` is not the innermost open scope,
    /// including when it was never begun or already ended.
    pub fn end_operation_scope(&mut self, id: u64) -> EditorCommandResult {
        match self.workspace.end_operation_scope(id) {
            Ok(()) => EditorCommandResult::succeeded(
                "Undo operation scope ended.",
                "history",
                vec![EditorRefreshHint::History],
            ),
            Err(error) => {
                EditorCommandResult::failed(error.to_string(), "history", EditorCommandErrorKind::State, Vec::new())
            }
        }
    }

    /// Run `edit` in an undo operation scope labelled `label`, so the edits
    /// it journals are one undo step under that label.
    pub fn in_operation_scope<T>(&mut self, label: &str, edit: impl FnOnce(&mut EditorSession) -> T) -> T {
        let scope = self.begin_operation_scope(label);
        let outcome = edit(self);
        let ended = self.end_operation_scope(scope);
        debug_assert!(ended.is_success());
        outcome
    }

    /// How many undo operation scopes are open.
    pub fn operation_scope_depth(&self) -> usize {
        self.workspace.state.operation_scope_depth()
    }

    #[cfg(test)]
    pub(crate) fn set_undo_history_limit(&mut self, bytes: usize) {
        self.workspace.state.set_undo_history_limit(bytes);
    }

    #[cfg(test)]
    pub(crate) fn asset_undo_op_count(&self) -> usize {
        self.workspace.asset_undo_op_count()
    }

    #[cfg(test)]
    pub(crate) fn asset_redo_op_count(&self) -> usize {
        self.workspace.asset_redo_op_count()
    }

    #[cfg(test)]
    pub(crate) fn asset_undo_retained_byte_copies(&self) -> usize {
        self.workspace.asset_undo_retained_byte_copies()
    }

    #[cfg(test)]
    pub(crate) fn asset_undo_retained_bytes(&self) -> usize {
        self.workspace.asset_undo_retained_bytes()
    }

    /// End every scope past `depth` that code left open, as its matching end
    /// would, and report it once in the Console: `cause` says what returned
    /// or reloaded with it open. Returns whether any scope was open.
    pub fn close_operation_scopes(&mut self, depth: usize, cause: &str) -> bool {
        let Some(label) = self.workspace.end_operation_scopes_past(depth) else {
            return false;
        };
        self.push_console_entry(ConsoleEntry::warn(
            format!(
                "Undo operation scope '{label}' was still open when {cause}; the session closed it. End every scope that is begun."
            ),
            "history",
        ));
        true
    }

    pub(super) fn refuse_history_replay(&self, action: &str) -> Option<EditorCommandResult> {
        if self.play_session_state().is_active() {
            return Some(EditorCommandResult::failed(
                format!("{action} is refused during Play."),
                "history",
                EditorCommandErrorKind::State,
                Vec::new(),
            ));
        }
        let label = self.workspace.state.open_operation_scope_label()?;
        Some(EditorCommandResult::failed(
            format!("{action} is refused while undo operation scope '{label}' is open; end it first."),
            "history",
            EditorCommandErrorKind::State,
            Vec::new(),
        ))
    }
}
