use std::collections::HashSet;

use super::EditorState;
use super::command_state::{EditorCommand, SelectionState};
use super::console::ConsoleEntry;
use super::operation_scopes::OperationScopeError;
use crate::{EditorHistoryReplay, EditorTransactionId};

/// An open undo operation scope that can either commit as one undo step or
/// abort and roll back every edit recorded inside it.
#[derive(Clone, Debug)]
pub struct AbortableOperationScope {
    pub(crate) id: u64,
    recorded_start: usize,
    selection: SelectionState,
    viewport_status: String,
}

/// An open multi-node Inspector edit scope that groups per-target commands into
/// one undo step while keeping the multi-selection intact across commit, undo
/// and redo.
pub(crate) struct MultiEditScope {
    inner: AbortableOperationScope,
}

impl EditorState {
    /// Count the `bytes` a session journal holds for `transaction_id` among
    /// what its undo step holds.
    pub(crate) fn count_journal_bytes(&mut self, transaction_id: EditorTransactionId, bytes: usize) {
        self.history.count_journal_bytes(transaction_id, bytes);
    }

    #[cfg(test)]
    pub(crate) fn set_undo_history_limit(&mut self, bytes: usize) {
        self.history.limit = bytes;
    }

    pub(crate) fn clear_undo_history(&mut self) {
        self.history.clear();
    }

    pub fn undo(&mut self) -> Option<EditorHistoryReplay> {
        let Some(command) = self.history.undo_stack.pop() else {
            self.push_console_entry(ConsoleEntry::warn("Nothing to undo.", "history"));
            return None;
        };

        let replay = EditorHistoryReplay::command(command.transaction_id(), command.label());
        command.undo(self);
        self.history.redo_stack.push(command);
        self.push_console_entry(ConsoleEntry::info(format!("Undid {}", replay.label), "history"));
        Some(replay)
    }

    pub fn redo(&mut self) -> Option<EditorHistoryReplay> {
        let Some(command) = self.history.redo_stack.pop() else {
            self.push_console_entry(ConsoleEntry::warn("Nothing to redo.", "history"));
            return None;
        };

        let replay = EditorHistoryReplay::command(command.transaction_id(), command.label());
        command.redo(self);
        self.history.undo_stack.push(command);
        self.push_console_entry(ConsoleEntry::info(format!("Redid {}", replay.label), "history"));
        Some(replay)
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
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
        let selection = self.current_selection();
        let viewport_status = self.viewport_status.clone();
        self.history.scopes.begin(label, selection, viewport_status)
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

    pub(crate) fn operation_scope_label_at(&self, depth: usize) -> Option<&str> {
        self.history.scopes.label_at(depth)
    }

    pub(crate) fn innermost_operation_scope_id(&self) -> Option<u64> {
        self.history.scopes.innermost_id()
    }

    pub(crate) fn innermost_operation_scope_start(&self) -> Option<usize> {
        self.history.scopes.innermost_recorded_start()
    }

    pub(crate) fn has_open_operation_scope(&self, id: u64) -> bool {
        self.history.scopes.has_open(id)
    }

    pub(crate) fn parent_and_innermost_scope_starts(&self, id: u64) -> Option<(usize, usize)> {
        self.history.scopes.parent_and_innermost_starts(id)
    }

    pub(crate) fn last_scope_assets_tx_before(
        &self,
        start: usize,
        tx: EditorTransactionId,
    ) -> Option<EditorTransactionId> {
        self.history.scopes.last_assets_tx_before(start, tx)
    }

    pub(crate) fn last_scope_assets_tx_in(&self, start: usize, end: usize) -> Option<EditorTransactionId> {
        self.history.scopes.last_assets_tx_in(start, end)
    }

    pub(crate) fn first_scope_assets_tx_from(&self, start: usize) -> Option<EditorTransactionId> {
        self.history.scopes.first_assets_tx_from(start)
    }

    pub(crate) fn merge_scope_asset_command(
        &mut self,
        kept_tx: EditorTransactionId,
        absorbed_tx: EditorTransactionId,
    ) -> bool {
        self.history.scopes.merge_asset_command(kept_tx, absorbed_tx)
    }

    pub(crate) fn drop_scope_asset_command(&mut self, tx: EditorTransactionId) -> bool {
        self.history.scopes.drop_asset_command(tx)
    }

    /// Keep `previous`'s open scopes open on this state's history, which
    /// replaces `previous`'s. What they recorded stays with the old history.
    pub(crate) fn adopt_operation_scopes(&mut self, previous: &EditorState) {
        self.history.scopes = previous.history.scopes.carried_over();
    }

    /// Begin an undo operation scope that may later commit via
    /// [`Self::end_operation_scope`] or roll back via [`Self::abort_operation_scope`].
    pub(crate) fn begin_abortable_operation_scope(&mut self, label: &str) -> AbortableOperationScope {
        let selection = self.current_selection();
        let viewport_status = self.viewport_status.clone();
        let recorded_start = self.history.scopes.recorded_len();
        let id = self
            .history
            .scopes
            .begin(label, selection.clone(), viewport_status.clone());
        AbortableOperationScope {
            id,
            recorded_start,
            selection,
            viewport_status,
        }
    }

    /// Abort `scope` (and any inner scopes opened inside it), undo every state
    /// command recorded since it began, restore selection and status, and return
    /// the aborted transaction ids newest-first.
    pub(crate) fn abort_operation_scope(
        &mut self,
        scope: AbortableOperationScope,
    ) -> Result<Vec<EditorTransactionId>, OperationScopeError> {
        let recorded = self.history.scopes.abort(scope.id, scope.recorded_start)?;
        Ok(self.rollback_aborted_commands(recorded, &scope.selection, &scope.viewport_status))
    }

    /// Abort the innermost open scope `id`, undoing every state command recorded
    /// since it began, restoring its pre-scope selection and status, and
    /// returning the aborted transaction ids newest-first.
    pub(crate) fn abort_operation_scope_id(
        &mut self,
        id: u64,
    ) -> Result<Vec<EditorTransactionId>, OperationScopeError> {
        let (recorded, selection, viewport_status) = self.history.scopes.abort_innermost(id)?;
        Ok(self.rollback_aborted_commands(recorded, &selection, &viewport_status))
    }

    fn rollback_aborted_commands(
        &mut self,
        recorded: Vec<EditorCommand>,
        selection: &SelectionState,
        viewport_status: &str,
    ) -> Vec<EditorTransactionId> {
        let mut transaction_ids = Vec::new();
        for command in recorded.iter().rev() {
            transaction_ids.extend(command.transaction_ids().into_iter().rev());
            command.undo(self);
        }
        self.apply_selection_state(selection, viewport_status);
        transaction_ids
    }

    /// Begin a multi-node edit scope that groups all recorded commands into one
    /// undo step and preserves the current selection across commit, undo and
    /// redo.
    pub(crate) fn begin_multi_edit_scope(&mut self, label: &str) -> MultiEditScope {
        MultiEditScope {
            inner: self.begin_abortable_operation_scope(label),
        }
    }

    /// Commit `scope`, rewriting every recorded command's saved selections to
    /// the original multi-selection and restoring that selection live.
    pub(crate) fn commit_multi_edit_scope(&mut self, scope: MultiEditScope) {
        let scope = scope.inner;
        for command in self.history.scopes.recorded_commands_from_mut(scope.recorded_start) {
            for selection in command.selections_mut() {
                *selection = scope.selection.clone();
            }
        }
        if self.current_selection() != scope.selection {
            let status = self.viewport_status.clone();
            self.apply_selection_state(&scope.selection, &status);
        }
        let _ = self.end_operation_scope(scope.id);
    }

    /// Roll back every command recorded inside `scope` and restore the original
    /// selection and viewport status.
    pub(crate) fn abort_multi_edit_scope(&mut self, scope: MultiEditScope) {
        let _ = self.abort_operation_scope(scope.inner);
    }

    pub(super) fn execute_command(&mut self, command: EditorCommand) {
        if let Some(command) = self.hold_world_command(command) {
            self.run_command(command);
        }
    }

    /// Record a custom step of the editor extension code labelled `label`;
    /// its commands live in the session's custom journal under the id this
    /// returns.
    pub(crate) fn record_custom_edit(&mut self, label: String) -> EditorTransactionId {
        let transaction_id = EditorTransactionId::new();
        self.execute_command(EditorCommand::Journaled { transaction_id, label });
        transaction_id
    }

    /// Put a barrier in the history behind the steps that hold any of
    /// `unplayable`, which can no longer replay: undo stops after the newest
    /// such step, and redo before the next one. What the open scopes
    /// recorded undoes as one step, so one such edit there drops them all.
    pub(crate) fn drop_history_behind(&mut self, unplayable: &HashSet<EditorTransactionId>) {
        let holds = |command: &EditorCommand| command.transaction_ids().iter().any(|id| unplayable.contains(id));
        let history = &mut self.history;
        if let Some(newest) = history.undo_stack.iter().rposition(|step| holds(step)) {
            history.undo_stack.drain(..=newest);
        }
        if let Some(next) = history.redo_stack.iter().rposition(|step| holds(step)) {
            history.redo_stack.drain(..=next);
        }
        if history.scopes.recorded_commands().any(holds) {
            history.scopes.forget_recorded();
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
        self.push_console_entry(ConsoleEntry::info(label, "command"));
    }
}
