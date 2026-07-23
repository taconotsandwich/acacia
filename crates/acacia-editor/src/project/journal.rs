use std::path::PathBuf;

use acacia_core::AssetId;

use crate::{EditorHistoryReplay, EditorTransactionId};

use super::paths::{apply_asset_file_moves, write_project_file_atomically};
use super::{import_project_file, EditorProjectError, ProjectImportOptions};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssetFilesystemOperation {
    pub transaction_id: EditorTransactionId,
    pub label: String,
    pub(super) project_dir: PathBuf,
    pub(super) before_registry_toml: String,
    pub(super) after_registry_toml: String,
    pub(super) moves: Vec<AssetFileMove>,
    /// In-place file rewrites snapshotted with their before/after bytes. Used by
    /// `set_asset_field` to journal a material source edit; empty for the
    /// move/rename/delete operations, which mutate the registry and file paths
    /// instead. On undo the `before` bytes are restored; on redo the `after`
    /// bytes are reapplied. Each rewritten asset is reimported afterwards.
    pub(super) rewrites: Vec<AssetFileRewrite>,
}

/// An in-place rewrite of an authored asset file, capturing the bytes before
/// and after the edit so undo/redo can restore either state exactly.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct AssetFileRewrite {
    /// Absolute path to the rewritten file.
    pub(super) file: PathBuf,
    /// Absolute path whose importer must run after the rewrite.
    pub(super) reimport_file: PathBuf,
    /// The asset id whose source this file is, so undo/redo can reimport it.
    pub(super) asset_id: AssetId,
    pub(super) before_bytes: Vec<u8>,
    pub(super) after_bytes: Vec<u8>,
}

impl AssetFilesystemOperation {
    pub fn has_effect(&self) -> bool {
        self.before_registry_toml != self.after_registry_toml
            || !self.moves.is_empty()
            || self
                .rewrites
                .iter()
                .any(|rewrite| rewrite.before_bytes != rewrite.after_bytes)
    }

    pub fn undo(&self) -> Result<EditorHistoryReplay, EditorProjectError> {
        apply_asset_file_moves(
            self.moves
                .iter()
                .rev()
                .cloned()
                .map(AssetFileMove::reversed),
        )?;
        std::fs::write(
            self.project_dir.join("assets.registry"),
            &self.before_registry_toml,
        )?;
        for rewrite in &self.rewrites {
            let file = self.rewrite_undo_path(&rewrite.file);
            write_project_file_atomically(&file, &rewrite.before_bytes)?;
            self.reimport_rewritten(&self.rewrite_undo_path(&rewrite.reimport_file))?;
        }
        Ok(self.replay_metadata(true))
    }

    pub fn redo(&self) -> Result<EditorHistoryReplay, EditorProjectError> {
        apply_asset_file_moves(self.moves.iter().cloned())?;
        std::fs::write(
            self.project_dir.join("assets.registry"),
            &self.after_registry_toml,
        )?;
        for rewrite in &self.rewrites {
            write_project_file_atomically(&rewrite.file, &rewrite.after_bytes)?;
            self.reimport_rewritten(&rewrite.reimport_file)?;
        }
        Ok(self.replay_metadata(false))
    }

    fn replay_metadata(&self, undo: bool) -> EditorHistoryReplay {
        let mut replay = EditorHistoryReplay::command(self.transaction_id, self.label.clone());
        if self.before_registry_toml != self.after_registry_toml {
            replay.add_path(self.project_dir.join("assets.registry"));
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

    /// Reimport the source asset behind a rewritten file so a running viewport
    /// observes the restored/reapplied bytes. Best-effort: an import failure
    /// (for example, when the asset has no importer) is not fatal to undo/redo.
    fn reimport_rewritten(
        &self,
        reimport_file: &std::path::Path,
    ) -> Result<(), EditorProjectError> {
        let _ = import_project_file(
            &self.project_dir,
            reimport_file,
            ProjectImportOptions::new(true),
        );
        Ok(())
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
    pub fn has_effect(&self) -> bool {
        self.before_bytes != self.after_bytes
    }

    pub fn undo(&self) -> Result<EditorHistoryReplay, EditorProjectError> {
        if self.created {
            if self.file.exists() {
                std::fs::remove_file(&self.file)?;
            }
        } else {
            write_project_file_atomically(&self.file, &self.before_bytes)?;
        }
        let mut replay = EditorHistoryReplay::command(self.transaction_id, self.label.clone());
        replay.add_path(self.file.clone());
        Ok(replay)
    }

    pub fn redo(&self) -> Result<EditorHistoryReplay, EditorProjectError> {
        write_project_file_atomically(&self.file, &self.after_bytes)?;
        let mut replay = EditorHistoryReplay::command(self.transaction_id, self.label.clone());
        replay.add_path(self.file.clone());
        Ok(replay)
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
