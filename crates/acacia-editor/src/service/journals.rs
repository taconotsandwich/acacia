use super::{project, EditorProjectError};
use crate::{EditorHistoryReplay, EditorTransactionId};

#[derive(Debug, Default)]
pub(super) struct AssetOperationJournal {
    undo_stack: Vec<project::AssetFilesystemOperation>,
    redo_stack: Vec<project::AssetFilesystemOperation>,
}

impl AssetOperationJournal {
    pub(super) fn push(&mut self, operation: project::AssetFilesystemOperation) {
        self.undo_stack.push(operation);
        self.redo_stack.clear();
    }

    pub(super) fn undo_if_matches(
        &mut self,
        transaction_id: Option<EditorTransactionId>,
    ) -> Result<Option<EditorHistoryReplay>, EditorProjectError> {
        let Some(transaction_id) = transaction_id else {
            return Ok(None);
        };
        let Some(operation) = self.undo_stack.last() else {
            return Ok(None);
        };
        if operation.transaction_id != transaction_id {
            return Ok(None);
        }
        let operation = operation.clone();
        let replay = operation.undo()?;
        let operation = self
            .undo_stack
            .pop()
            .expect("last operation checked above should exist");
        self.redo_stack.push(operation);
        Ok(Some(replay))
    }

    pub(super) fn redo_if_matches(
        &mut self,
        transaction_id: Option<EditorTransactionId>,
    ) -> Result<Option<EditorHistoryReplay>, EditorProjectError> {
        let Some(transaction_id) = transaction_id else {
            return Ok(None);
        };
        let Some(operation) = self.redo_stack.last() else {
            return Ok(None);
        };
        if operation.transaction_id != transaction_id {
            return Ok(None);
        }
        let operation = operation.clone();
        let replay = operation.redo()?;
        let operation = self
            .redo_stack
            .pop()
            .expect("last operation checked above should exist");
        self.undo_stack.push(operation);
        Ok(Some(replay))
    }
}

/// Undo/redo journal for project-settings file edits. Parallel to
/// [`AssetOperationJournal`] but for `settings/project/<key>.acaciadata` files,
/// which are *not* registry assets and need no reimport: each operation just
/// restores the prior bytes (or deletes a file the edit created). Like the asset
/// journal, an undo/redo only fires when the engine command journal's next
/// transaction id matches the operation that recorded it.
#[derive(Debug, Default)]
pub(super) struct SettingsOperationJournal {
    undo_stack: Vec<project::SettingsFileRewrite>,
    redo_stack: Vec<project::SettingsFileRewrite>,
}

impl SettingsOperationJournal {
    pub(super) fn push(&mut self, operation: project::SettingsFileRewrite) {
        self.undo_stack.push(operation);
        self.redo_stack.clear();
    }

    pub(super) fn undo_if_matches(
        &mut self,
        transaction_id: Option<EditorTransactionId>,
    ) -> Result<Option<EditorHistoryReplay>, EditorProjectError> {
        let Some(transaction_id) = transaction_id else {
            return Ok(None);
        };
        let Some(operation) = self.undo_stack.last() else {
            return Ok(None);
        };
        if operation.transaction_id != transaction_id {
            return Ok(None);
        }
        let operation = operation.clone();
        let replay = operation.undo()?;
        let operation = self
            .undo_stack
            .pop()
            .expect("last operation checked above should exist");
        self.redo_stack.push(operation);
        Ok(Some(replay))
    }

    pub(super) fn redo_if_matches(
        &mut self,
        transaction_id: Option<EditorTransactionId>,
    ) -> Result<Option<EditorHistoryReplay>, EditorProjectError> {
        let Some(transaction_id) = transaction_id else {
            return Ok(None);
        };
        let Some(operation) = self.redo_stack.last() else {
            return Ok(None);
        };
        if operation.transaction_id != transaction_id {
            return Ok(None);
        }
        let operation = operation.clone();
        let replay = operation.redo()?;
        let operation = self
            .redo_stack
            .pop()
            .expect("last operation checked above should exist");
        self.undo_stack.push(operation);
        Ok(Some(replay))
    }
}
