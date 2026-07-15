use super::{project, EditorProjectError};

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
        label: Option<&str>,
    ) -> Result<bool, EditorProjectError> {
        let Some(label) = label else {
            return Ok(false);
        };
        let Some(operation) = self.undo_stack.last() else {
            return Ok(false);
        };
        if operation.label != label {
            return Ok(false);
        }
        let operation = operation.clone();
        operation.undo()?;
        let operation = self
            .undo_stack
            .pop()
            .expect("last operation checked above should exist");
        self.redo_stack.push(operation);
        Ok(true)
    }

    pub(super) fn redo_if_matches(
        &mut self,
        label: Option<&str>,
    ) -> Result<bool, EditorProjectError> {
        let Some(label) = label else {
            return Ok(false);
        };
        let Some(operation) = self.redo_stack.last() else {
            return Ok(false);
        };
        if operation.label != label {
            return Ok(false);
        }
        let operation = operation.clone();
        operation.redo()?;
        let operation = self
            .redo_stack
            .pop()
            .expect("last operation checked above should exist");
        self.undo_stack.push(operation);
        Ok(true)
    }
}

/// Undo/redo journal for project-settings file edits. Parallel to
/// [`AssetOperationJournal`] but for `settings/project/<key>.acaciadata` files,
/// which are *not* registry assets and need no reimport: each operation just
/// restores the prior bytes (or deletes a file the edit created). Like the asset
/// journal, an undo/redo only fires when the engine command journal's next label
/// matches the operation that recorded it, so the two journals stay in lockstep.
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
        label: Option<&str>,
    ) -> Result<bool, EditorProjectError> {
        let Some(label) = label else {
            return Ok(false);
        };
        let Some(operation) = self.undo_stack.last() else {
            return Ok(false);
        };
        if operation.label != label {
            return Ok(false);
        }
        let operation = operation.clone();
        operation.undo()?;
        let operation = self
            .undo_stack
            .pop()
            .expect("last operation checked above should exist");
        self.redo_stack.push(operation);
        Ok(true)
    }

    pub(super) fn redo_if_matches(
        &mut self,
        label: Option<&str>,
    ) -> Result<bool, EditorProjectError> {
        let Some(label) = label else {
            return Ok(false);
        };
        let Some(operation) = self.redo_stack.last() else {
            return Ok(false);
        };
        if operation.label != label {
            return Ok(false);
        }
        let operation = operation.clone();
        operation.redo()?;
        let operation = self
            .redo_stack
            .pop()
            .expect("last operation checked above should exist");
        self.undo_stack.push(operation);
        Ok(true)
    }
}
