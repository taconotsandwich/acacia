use super::{
    EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, EditorRefreshHint, EditorSession, PreviewSubject,
    project,
};

impl EditorSession {
    pub fn save_world(&mut self) -> EditorCommandResult {
        let result = project::save_project_world_from_state(&mut self.workspace.state);
        match result {
            Ok(()) => {
                self.workspace.state.mark_world_saved();
                EditorCommandResult::succeeded(
                    "World saved.",
                    "project",
                    vec![EditorRefreshHint::World, EditorRefreshHint::Console],
                )
            }
            Err(err) => self.report_project_error("Save failed", "project", err),
        }
    }

    /// Create a fresh empty world in memory. Not written until saved.
    pub fn new_world(&mut self, relative_path: Option<String>) -> EditorCommandResult {
        self.new_world_with_root(relative_path, crate::state::NodeDimension::D3)
    }

    /// Create a new node file whose root carries `root_dimension`. The root's kind
    /// fixes the whole file's computed dimension: a 3D root (the default) is the
    /// historical behavior, a 2D root carries an identity `transform_2d`, and a
    /// General root is a file of pure logic with no transform tree.
    pub fn new_world_with_root(
        &mut self,
        relative_path: Option<String>,
        root_dimension: crate::state::NodeDimension,
    ) -> EditorCommandResult {
        let path = relative_path
            .filter(|path| !path.trim().is_empty())
            .unwrap_or_else(|| "assets/worlds/untitled.acacia".to_string());
        self.previews_document_closed(PreviewSubject::World);
        self.workspace.state.new_world_with_root(path, root_dimension);
        self.presentation.reparent_marked_node.clear();
        EditorCommandResult::succeeded(
            format!("Created a new {} world.", crate::state::dimension_label(root_dimension)),
            "project",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    /// Open a project-relative world file as the active document.
    pub fn open_world(&mut self, relative_path: &str) -> EditorCommandResult {
        if self.workspace.state.project_path().is_empty() {
            return self.report_project_error(
                "Open world failed",
                "project",
                project::EditorProjectError::NoOpenProject,
            );
        }
        match project::load_project_world_file(std::path::Path::new(self.workspace.state.project_path()), relative_path)
        {
            Ok((path, node_file)) => {
                if let Err(error) = self.workspace.state.load_world_document(path, node_file) {
                    return self.report_project_error("Open world failed", "project", error.into());
                }
                self.previews_document_closed(PreviewSubject::World);
                self.presentation.reparent_marked_node.clear();
                if let Err(error) = self.workspace.state.validate_and_sweep_reference_graphs() {
                    let message = format!("Open world failed: {error}");
                    self.workspace.state.report_error(&message, "project");
                    return EditorCommandResult::failed(
                        message,
                        "project",
                        EditorCommandErrorKind::State,
                        vec![EditorRefreshHint::Console, EditorRefreshHint::World],
                    );
                }
                EditorCommandResult::succeeded(
                    format!("Opened world {relative_path}."),
                    "project",
                    vec![
                        EditorRefreshHint::World,
                        EditorRefreshHint::Inspector,
                        EditorRefreshHint::Console,
                        EditorRefreshHint::History,
                    ],
                )
            }
            Err(err) => self.report_project_error("Open world failed", "project", err),
        }
    }

    /// Repoint the active world document at `relative_path` and save it there.
    pub fn save_world_as(&mut self, relative_path: &str) -> EditorCommandResult {
        let previous_path = self.workspace.state.world_document_path().map(str::to_string);
        if let Err(err) = self.workspace.state.set_world_document_path(relative_path) {
            let message = format!("Save As failed: {err}");
            self.workspace.state.report_error(&message, "project");
            return EditorCommandResult::failed(
                message,
                "project",
                EditorCommandErrorKind::State,
                vec![EditorRefreshHint::Console],
            );
        }
        let result = self.save_world();
        if result.status == EditorCommandStatus::Failed
            && let Some(path) = previous_path
            && let Err(err) = self.workspace.state.set_world_document_path(path)
        {
            self.workspace
                .state
                .report_error(format!("Save As rollback failed: {err}"), "project");
        }
        result
    }

    pub fn close_world_document(&mut self) -> EditorCommandResult {
        if self.workspace.state.world_document_path().is_none() {
            let message = "Close failed: no editable world document is loaded.".to_string();
            self.workspace.state.report_error(&message, "project");
            return EditorCommandResult::failed(
                message,
                "project",
                EditorCommandErrorKind::State,
                vec![EditorRefreshHint::Console],
            );
        }
        self.previews_document_closed(PreviewSubject::World);
        self.workspace.state.close_world_document();
        self.presentation.reparent_marked_node.clear();
        EditorCommandResult::succeeded(
            "Closed world document.",
            "project",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
    }

    /// Monotonic generation identifying the loaded world document instance;
    /// advances on open, reload, revert, close, or project switch while staying
    /// unchanged on Save As.
    pub fn world_document_generation(&self) -> u64 {
        self.workspace.state.world_document_generation()
    }

    /// The newest command the next undo would revert and the first the next
    /// redo would replay. Recording, undoing or redoing a change, or clearing
    /// the history, changes them.
    pub fn undo_history_head(&self) -> (Option<crate::EditorTransactionId>, Option<crate::EditorTransactionId>) {
        (
            self.workspace.state.next_undo_transaction_ids().first().copied(),
            self.workspace.state.next_redo_transaction_ids().first().copied(),
        )
    }

    /// Whether an undo step is available now, matching `EditorUndo.CanUndo`.
    pub fn can_undo(&self) -> bool {
        !self.play_session_state().is_active() && self.workspace.state.can_undo()
    }

    /// Whether a redo step is available now, matching `EditorUndo.CanRedo`.
    pub fn can_redo(&self) -> bool {
        !self.play_session_state().is_active() && self.workspace.state.can_redo()
    }

    /// Label of the next undo step, matching `EditorUndo.NextUndoLabel`.
    pub fn next_undo_label(&self) -> Option<&str> {
        self.workspace.state.next_undo_label().filter(|label| !label.is_empty())
    }

    /// Label of the next redo step, matching `EditorUndo.NextRedoLabel`.
    pub fn next_redo_label(&self) -> Option<&str> {
        self.workspace.state.next_redo_label().filter(|label| !label.is_empty())
    }

    pub fn undo(&mut self) -> EditorCommandResult {
        if let Some(refused) = self.refuse_history_replay("Undo") {
            return refused;
        }
        let transaction_ids = self.workspace.state.next_undo_transaction_ids();
        let filesystem_replays = match self.workspace.undo_operation(&transaction_ids) {
            Ok(replays) => replays,
            Err(err) => return self.report_project_error("Undo failed", "history", err),
        };
        if let Err(error) = self.extensions.custom_operations_mut().replay(&transaction_ids, true) {
            let made: Vec<_> = transaction_ids.iter().rev().copied().collect();
            let _ = self.workspace.redo_operation(&made);
            return self.report_history_failure("Undo failed", &error);
        }
        let history_replay = self.workspace.state.undo().map(|mut replay| {
            for filesystem_replay in filesystem_replays {
                replay.absorb_filesystem(filesystem_replay);
            }
            replay
        });
        if history_replay.is_none() {
            return EditorCommandResult::no_op("Nothing to undo.", "history", vec![EditorRefreshHint::Console]);
        }
        self.notify_session_lifecycle(crate::package::SessionEvent::HistoryReplayed(history_replay.as_ref()));
        self.previews_history_replayed(history_replay.as_ref());
        self.reconcile_presentation_selection();
        EditorCommandResult::succeeded(
            "Undo requested.",
            "history",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
        .with_history_replay(history_replay)
    }

    pub fn redo(&mut self) -> EditorCommandResult {
        if let Some(refused) = self.refuse_history_replay("Redo") {
            return refused;
        }
        let transaction_ids = self.workspace.state.next_redo_transaction_ids();
        let filesystem_replays = match self.workspace.redo_operation(&transaction_ids) {
            Ok(replays) => replays,
            Err(err) => return self.report_project_error("Redo failed", "history", err),
        };
        if let Err(error) = self.extensions.custom_operations_mut().replay(&transaction_ids, false) {
            let newest_first: Vec<_> = transaction_ids.iter().rev().copied().collect();
            let _ = self.workspace.undo_operation(&newest_first);
            return self.report_history_failure("Redo failed", &error);
        }
        let history_replay = self.workspace.state.redo().map(|mut replay| {
            for filesystem_replay in filesystem_replays {
                replay.absorb_filesystem(filesystem_replay);
            }
            replay
        });
        if history_replay.is_none() {
            return EditorCommandResult::no_op("Nothing to redo.", "history", vec![EditorRefreshHint::Console]);
        }
        self.notify_session_lifecycle(crate::package::SessionEvent::HistoryReplayed(history_replay.as_ref()));
        self.previews_history_replayed(history_replay.as_ref());
        self.reconcile_presentation_selection();
        EditorCommandResult::succeeded(
            "Redo requested.",
            "history",
            vec![
                EditorRefreshHint::World,
                EditorRefreshHint::Inspector,
                EditorRefreshHint::Console,
                EditorRefreshHint::History,
            ],
        )
        .with_history_replay(history_replay)
    }
}
