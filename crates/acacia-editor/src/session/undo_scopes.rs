use super::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
use crate::state::ConsoleEntry;

impl EditorSession {
    /// Open an undo operation scope and return its id. Every journaled edit
    /// until the matching [`Self::end_operation_scope`] lands in one undo step
    /// under `label`. Scopes nest: only the outermost one makes the step, and
    /// a scope that records nothing makes none.
    pub fn begin_operation_scope(&mut self, label: &str) -> u64 {
        self.workspace.state.begin_operation_scope(label)
    }

    /// End scope `id`. It fails when `id` is not the innermost open scope,
    /// including when it was never begun or already ended.
    pub fn end_operation_scope(&mut self, id: u64) -> EditorCommandResult {
        match self.workspace.state.end_operation_scope(id) {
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
    pub(crate) fn in_operation_scope<T>(&mut self, label: &str, edit: impl FnOnce(&mut EditorSession) -> T) -> T {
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

    /// End every scope past `depth` that code left open, as its matching end
    /// would, and report it once in the Console: `cause` says what returned
    /// or reloaded with it open. Returns whether any scope was open.
    pub fn close_operation_scopes(&mut self, depth: usize, cause: &str) -> bool {
        let Some(label) = self.workspace.state.end_operation_scopes_past(depth) else {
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
