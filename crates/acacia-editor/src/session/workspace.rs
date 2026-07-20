use std::sync::{Arc, Mutex};

use crate::state::EditorState;
use crate::{EditorHistoryReplay, EditorTransactionId};

use super::project;
use crate::project::EditorProjectError;

#[derive(Debug, Default)]
pub(super) struct OperationHistory {
    asset_undo: Vec<project::AssetFilesystemOperation>,
    asset_redo: Vec<project::AssetFilesystemOperation>,
    settings_undo: Vec<project::SettingsFileRewrite>,
    settings_redo: Vec<project::SettingsFileRewrite>,
}

impl OperationHistory {
    pub(super) fn record_asset(&mut self, operation: project::AssetFilesystemOperation) {
        self.asset_undo.push(operation);
        self.asset_redo.clear();
    }

    pub(super) fn record_settings(&mut self, operation: project::SettingsFileRewrite) {
        self.settings_undo.push(operation);
        self.settings_redo.clear();
    }

    pub(super) fn undo_if_matches(
        &mut self,
        transaction_id: Option<EditorTransactionId>,
    ) -> Result<Vec<EditorHistoryReplay>, EditorProjectError> {
        let Some(transaction_id) = transaction_id else {
            return Ok(Vec::new());
        };
        let mut replays = Vec::new();
        if self
            .asset_undo
            .last()
            .is_some_and(|operation| operation.transaction_id == transaction_id)
        {
            let operation = self
                .asset_undo
                .last()
                .expect("matching asset operation checked above")
                .clone();
            replays.push(operation.undo()?);
            self.asset_redo.push(
                self.asset_undo
                    .pop_if(|operation| operation.transaction_id == transaction_id)
                    .expect("matching asset operation checked above"),
            );
        }
        if self
            .settings_undo
            .last()
            .is_some_and(|operation| operation.transaction_id == transaction_id)
        {
            let operation = self
                .settings_undo
                .last()
                .expect("matching settings operation checked above")
                .clone();
            replays.push(operation.undo()?);
            self.settings_redo.push(
                self.settings_undo
                    .pop_if(|operation| operation.transaction_id == transaction_id)
                    .expect("matching settings operation checked above"),
            );
        }
        Ok(replays)
    }

    pub(super) fn redo_if_matches(
        &mut self,
        transaction_id: Option<EditorTransactionId>,
    ) -> Result<Vec<EditorHistoryReplay>, EditorProjectError> {
        let Some(transaction_id) = transaction_id else {
            return Ok(Vec::new());
        };
        let mut replays = Vec::new();
        if self
            .asset_redo
            .last()
            .is_some_and(|operation| operation.transaction_id == transaction_id)
        {
            let operation = self
                .asset_redo
                .last()
                .expect("matching asset operation checked above")
                .clone();
            replays.push(operation.redo()?);
            self.asset_undo.push(
                self.asset_redo
                    .pop_if(|operation| operation.transaction_id == transaction_id)
                    .expect("matching asset operation checked above"),
            );
        }
        if self
            .settings_redo
            .last()
            .is_some_and(|operation| operation.transaction_id == transaction_id)
        {
            let operation = self
                .settings_redo
                .last()
                .expect("matching settings operation checked above")
                .clone();
            replays.push(operation.redo()?);
            self.settings_undo.push(
                self.settings_redo
                    .pop_if(|operation| operation.transaction_id == transaction_id)
                    .expect("matching settings operation checked above"),
            );
        }
        Ok(replays)
    }
}

/// Cohesive ownership boundary for the currently authored project.
///
/// Project replacement swaps the state and clears its matching filesystem
/// history together while retaining the import gate shared with background
/// workers.
#[derive(Debug)]
pub(super) struct WorkspaceDomain {
    pub(super) state: EditorState,
    history: OperationHistory,
    import_gate: Arc<Mutex<()>>,
}

impl Default for WorkspaceDomain {
    fn default() -> Self {
        Self::from_state(EditorState::default())
    }
}

impl WorkspaceDomain {
    pub(super) fn from_state(state: EditorState) -> Self {
        Self {
            state,
            history: OperationHistory::default(),
            import_gate: Arc::new(Mutex::new(())),
        }
    }

    pub(super) fn replace_state(&mut self, state: EditorState) {
        self.state = state;
        self.history = OperationHistory::default();
    }

    pub(super) fn import_gate(&self) -> Arc<Mutex<()>> {
        Arc::clone(&self.import_gate)
    }

    pub(super) fn record_asset_operation(&mut self, operation: project::AssetFilesystemOperation) {
        self.history.record_asset(operation);
    }

    pub(super) fn record_settings_operation(&mut self, operation: project::SettingsFileRewrite) {
        self.history.record_settings(operation);
    }

    pub(super) fn undo_operation(
        &mut self,
        transaction_id: Option<EditorTransactionId>,
    ) -> Result<Vec<EditorHistoryReplay>, EditorProjectError> {
        self.history.undo_if_matches(transaction_id)
    }

    pub(super) fn redo_operation(
        &mut self,
        transaction_id: Option<EditorTransactionId>,
    ) -> Result<Vec<EditorHistoryReplay>, EditorProjectError> {
        self.history.redo_if_matches(transaction_id)
    }
}
