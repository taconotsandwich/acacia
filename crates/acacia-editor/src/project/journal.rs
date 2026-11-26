use std::path::PathBuf;

use acacia_asset::Sha256Digest;
use acacia_core::AssetId;
use acacia_import::ProjectImportService;

use crate::{EditorHistoryReplay, EditorTransactionId};

use super::EditorProjectError;
use super::paths::{apply_asset_file_moves, write_project_file_atomically};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssetFilesystemOperation {
    pub transaction_id: EditorTransactionId,
    pub label: String,
    pub(super) project_dir: PathBuf,
    pub(crate) before_generation_sha256: acacia_asset::Sha256Digest,
    pub(crate) after_generation_sha256: acacia_asset::Sha256Digest,
    pub(super) moves: Vec<AssetFileMove>,
    /// In-place file rewrites snapshotted with their before/after bytes. Used by
    /// `set_asset_field` to journal a material source edit; empty for the
    /// move/rename/delete operations, which mutate the registry and file paths
    /// instead. On undo the `before` bytes are restored; on redo the `after`
    /// bytes are reapplied while the matching immutable import generation is
    /// activated.
    pub(super) rewrites: Vec<AssetFileRewrite>,
}

/// An in-place rewrite of an authored asset file, capturing the bytes before
/// and after the edit so undo/redo can restore either state exactly.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct AssetFileRewrite {
    /// Absolute path to the rewritten file.
    pub(super) file: PathBuf,
    /// Absolute source path associated with the restored import generation.
    pub(super) reimport_file: PathBuf,
    /// The asset id whose source this file is, so undo/redo can reimport it.
    pub(super) asset_id: AssetId,
    /// None means the edit created this file; Some(empty) preserves an empty file.
    pub(super) before_bytes: Option<Vec<u8>>,
    pub(super) after_bytes: Vec<u8>,
}

impl AssetFilesystemOperation {
    /// An edit under `label` that left the project at `generation`.
    pub fn unchanged(label: String, project_dir: PathBuf, generation: Sha256Digest) -> Self {
        Self {
            transaction_id: EditorTransactionId::new(),
            label,
            project_dir,
            before_generation_sha256: generation.clone(),
            after_generation_sha256: generation,
            moves: Vec::new(),
            rewrites: Vec::new(),
        }
    }

    /// The assets and files this operation changed when it was applied.
    pub(crate) fn touched(&self) -> (Vec<AssetId>, Vec<PathBuf>) {
        let asset_ids = self.rewrites.iter().map(|rewrite| rewrite.asset_id);
        let moved = self
            .moves
            .iter()
            .flat_map(|file_move| [file_move.from.clone(), file_move.to.clone()]);
        let rewritten = self
            .rewrites
            .iter()
            .flat_map(|rewrite| [rewrite.file.clone(), rewrite.reimport_file.clone()]);
        (asset_ids.collect(), moved.chain(rewritten).collect())
    }

    /// The import generation redo replays from, which undo restores.
    pub fn before_generation(&self) -> &acacia_asset::Sha256Digest {
        &self.before_generation_sha256
    }

    /// The import generation undo replays from, which redo restores.
    pub fn after_generation(&self) -> &acacia_asset::Sha256Digest {
        &self.after_generation_sha256
    }

    pub fn has_effect(&self) -> bool {
        self.before_generation_sha256 != self.after_generation_sha256
            || !self.moves.is_empty()
            || self.rewrites.iter().any(|rewrite| {
                rewrite.before_bytes.as_deref() != Some(rewrite.after_bytes.as_slice())
            })
    }

    pub fn undo(
        &self,
        import_service: &ProjectImportService,
    ) -> Result<EditorHistoryReplay, EditorProjectError> {
        self.validate_import_service(import_service)?;
        self.require_rewrite_sources(true)?;
        let activation = import_service.prepare_generation_activation(
            &self.after_generation_sha256,
            &self.before_generation_sha256,
        )?;
        let head_path = activation.head_path();
        apply_asset_file_moves(
            self.moves
                .iter()
                .rev()
                .cloned()
                .map(AssetFileMove::reversed),
        )?;
        for rewrite in &self.rewrites {
            let file = self.rewrite_undo_path(&rewrite.file);
            if let Some(bytes) = &rewrite.before_bytes {
                write_project_file_atomically(&file, bytes)?;
            } else {
                std::fs::remove_file(&file)?;
            }
        }
        activation.commit()?;
        Ok(self.replay_metadata(true, head_path))
    }

    pub fn redo(
        &self,
        import_service: &ProjectImportService,
    ) -> Result<EditorHistoryReplay, EditorProjectError> {
        self.validate_import_service(import_service)?;
        self.require_rewrite_sources(false)?;
        let activation = import_service.prepare_generation_activation(
            &self.before_generation_sha256,
            &self.after_generation_sha256,
        )?;
        let head_path = activation.head_path();
        apply_asset_file_moves(self.moves.iter().cloned())?;
        for rewrite in &self.rewrites {
            write_project_file_atomically(&rewrite.file, &rewrite.after_bytes)?;
        }
        activation.commit()?;
        Ok(self.replay_metadata(false, head_path))
    }

    /// Refuse a replay before it moves or writes anything when a file it
    /// rewrites no longer holds what the other direction left there.
    fn require_rewrite_sources(&self, undo: bool) -> Result<(), EditorProjectError> {
        for rewrite in &self.rewrites {
            if undo {
                require_unchanged(&rewrite.file, Some(&rewrite.after_bytes))?;
            } else {
                require_unchanged(
                    &self.rewrite_undo_path(&rewrite.file),
                    rewrite.before_bytes.as_deref(),
                )?;
            }
        }
        Ok(())
    }

    fn validate_import_service(
        &self,
        import_service: &ProjectImportService,
    ) -> Result<(), EditorProjectError> {
        let project_dir = self.project_dir.canonicalize()?;
        if project_dir != import_service.project_root() {
            return Err(EditorProjectError::InvalidPath(
                self.project_dir.display().to_string(),
            ));
        }
        Ok(())
    }

    fn replay_metadata(&self, undo: bool, head_path: PathBuf) -> EditorHistoryReplay {
        let mut replay = EditorHistoryReplay::command(self.transaction_id, self.label.clone());
        if self.before_generation_sha256 != self.after_generation_sha256 {
            replay.add_path(head_path);
        }
        for file_move in &self.moves {
            // Both names are useful to open sessions: one disappeared and the
            // other appeared during this replay.
            replay.add_path(file_move.from.clone());
            replay.add_path(file_move.to.clone());
        }
        for rewrite in &self.rewrites {
            replay.add_asset(rewrite.asset_id);
            let file = if undo {
                self.rewrite_undo_path(&rewrite.file)
            } else {
                rewrite.file.clone()
            };
            let reimport_file = if undo {
                self.rewrite_undo_path(&rewrite.reimport_file)
            } else {
                rewrite.reimport_file.clone()
            };
            replay.add_path(file);
            replay.add_path(reimport_file);
        }
        replay
    }

    fn rewrite_undo_path(&self, path: &std::path::Path) -> PathBuf {
        self.moves
            .iter()
            .find(|file_move| file_move.to == path)
            .map(|file_move| file_move.from.clone())
            .unwrap_or_else(|| path.to_path_buf())
    }
}

/// Refuses a replay when `file` no longer holds the bytes this operation left
/// or found there, or for `None`, when a file this operation created has
/// appeared again: writing it would overwrite an edit made outside the
/// editor.
fn require_unchanged(
    file: &std::path::Path,
    expected: Option<&[u8]>,
) -> Result<(), EditorProjectError> {
    let current = match std::fs::read(file) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    if current.as_deref() == expected {
        Ok(())
    } else {
        Err(EditorProjectError::ExternalAssetChange(
            file.display().to_string(),
        ))
    }
}

/// An undoable in-place rewrite of a single `settings/project/<key>.acaciadata`
/// file. Parallel to [`AssetFileRewrite`] but with no registry or reimport:
/// settings files are plain TOML the runtime loads per provider, so undo/redo
/// only restore the file bytes (or delete a file the edit created). The
/// `transaction_id` matches the engine command-history entry stamped by
/// [`EditorState::record_settings_edit`], so labels remain display-only.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettingsFileRewrite {
    pub(super) related: Vec<acacia_project::classification::FileChange>,
    pub transaction_id: EditorTransactionId,
    pub label: String,
    /// Absolute path to the rewritten `.acaciadata` file.
    pub(super) file: PathBuf,
    /// Whether the edit created `file`. Undo removes a newly created file.
    pub(super) created: bool,
    pub(super) before_bytes: Vec<u8>,
    pub(super) after_bytes: Vec<u8>,
}

impl SettingsFileRewrite {
    fn changes(&self) -> Vec<acacia_project::classification::FileChange> {
        let mut changes = vec![acacia_project::classification::FileChange {
            path: self.file.clone(),
            before: (!self.created).then(|| self.before_bytes.clone()),
            after: Some(self.after_bytes.clone()),
        }];
        changes.extend(self.related.clone());
        changes
    }
    pub fn has_effect(&self) -> bool {
        self.created
            || self.before_bytes != self.after_bytes
            || self
                .related
                .iter()
                .any(|change| change.before != change.after)
    }
    fn replay(&self, reverse: bool) -> Result<EditorHistoryReplay, EditorProjectError> {
        let changes = self.changes();
        acacia_project::classification::apply_changes(&changes, reverse).map_err(|message| {
            EditorProjectError::InvalidSettingsFieldValue {
                field: self.file.display().to_string(),
                message,
            }
        })?;
        let mut replay = EditorHistoryReplay::command(self.transaction_id, self.label.clone());
        for change in changes {
            replay.add_path(change.path);
        }
        Ok(replay)
    }
    pub fn undo(&self) -> Result<EditorHistoryReplay, EditorProjectError> {
        self.replay(true)
    }
    pub fn redo(&self) -> Result<EditorHistoryReplay, EditorProjectError> {
        self.replay(false)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct AssetFileMove {
    pub(super) from: PathBuf,
    pub(super) to: PathBuf,
}

impl AssetFileMove {
    pub(super) fn reversed(self) -> Self {
        Self {
            from: self.to,
            to: self.from,
        }
    }
}

#[cfg(test)]
#[path = "../tests/project/journal.rs"]
mod tests;
