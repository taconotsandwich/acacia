use super::command_state::EditorCommand;
use super::console::ConsoleEntry;
use super::operation_scopes::OperationScopeError;
use super::EditorState;
use crate::{EditorHistoryReplay, EditorTransactionId};

impl EditorState {
    pub(crate) fn clear_undo_history(&mut self) {
        self.history.clear();
    }

    pub fn undo(&mut self) -> Option<EditorHistoryReplay> {
        let Some(command) = self.history.undo_stack.pop() else {
            self.console_entries
                .push(ConsoleEntry::warn("Nothing to undo.", "history"));
            return None;
        };

        let replay = EditorHistoryReplay::command(command.transaction_id(), command.label());
        command.undo(self);
        self.history.redo_stack.push(command);
        self.console_entries.push(ConsoleEntry::info(
            format!("Undid {}", replay.label),
            "history",
        ));
        Some(replay)
    }

    pub fn redo(&mut self) -> Option<EditorHistoryReplay> {
        let Some(command) = self.history.redo_stack.pop() else {
            self.console_entries
                .push(ConsoleEntry::warn("Nothing to redo.", "history"));
            return None;
        };

        let replay = EditorHistoryReplay::command(command.transaction_id(), command.label());
        command.redo(self);
        self.history.undo_stack.push(command);
        self.console_entries.push(ConsoleEntry::info(
            format!("Redid {}", replay.label),
            "history",
        ));
        Some(replay)
    }

    pub fn next_undo_label(&self) -> Option<&str> {
        self.history.undo_label()
    }

    pub fn next_redo_label(&self) -> Option<&str> {
        self.history.redo_label()
    }

    /// The transactions the next undo reverts, newest first: one, or every
    /// one an undo operation scope grouped.
    pub fn next_undo_transaction_ids(&self) -> Vec<EditorTransactionId> {
        self.history.undo_transaction_ids()
    }

    /// The transactions the next redo replays, in the order they were made.
    pub fn next_redo_transaction_ids(&self) -> Vec<EditorTransactionId> {
        self.history.redo_transaction_ids()
    }

    /// Open an undo operation scope and return its id. Every command recorded
    /// until the outermost open scope ends becomes one undo step under that
    /// scope's label.
    pub(crate) fn begin_operation_scope(&mut self, label: &str) -> u64 {
        self.history.scopes.begin(label)
    }

    /// End scope `id`, which must be the innermost open one.
    pub(crate) fn end_operation_scope(&mut self, id: u64) -> Result<(), OperationScopeError> {
        self.history.end_scope(id)
    }

    /// How many undo operation scopes are open.
    pub(crate) fn operation_scope_depth(&self) -> usize {
        self.history.scopes.depth()
    }

    /// The label of the outermost open scope, the one whose step the edits
    /// recorded now will land in.
    pub(crate) fn open_operation_scope_label(&self) -> Option<&str> {
        self.history.scopes.outermost_label()
    }

    /// End every scope past `depth`, innermost first, and return the label
    /// of the outermost one ended.
    pub(crate) fn end_operation_scopes_past(&mut self, depth: usize) -> Option<String> {
        self.history.end_scopes_past(depth)
    }

    /// Keep `previous`'s open scopes open on this state's history, which
    /// replaces `previous`'s. What they recorded stays with the old history.
    pub(crate) fn adopt_operation_scopes(&mut self, previous: &EditorState) {
        self.history.scopes = previous.history.scopes.carried_over();
    }

    pub(super) fn execute_command(&mut self, command: EditorCommand) {
        if let Some(command) = self.hold_world_command(command) {
            self.run_command(command);
        }
    }

    pub(crate) fn same_world_nodes(&self, other: &Self) -> bool {
        self.nodes == other.nodes
    }

    pub(crate) fn record_applied_world_edit(&mut self, label: &str, previous: &Self) {
        if self.same_world_nodes(previous) {
            return;
        }
        let mut before = previous.current_world_state();
        // Recording an edit must not manufacture a selection change from
        // the detached validation session.
        before.selection = self.current_selection();
        before.viewport_status = self.viewport_status.clone();
        let after = self.current_world_state();
        self.history.push(EditorCommand::World {
            transaction_id: crate::EditorTransactionId::new(),
            label: label.to_string(),
            before,
            after,
        });
    }

    pub(super) fn run_command(&mut self, command: EditorCommand) {
        let label = command.label().to_string();
        command.redo(self);
        self.history.push(command);
        self.console_entries
            .push(ConsoleEntry::info(label, "command"));
    }
}
