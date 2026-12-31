#[cfg(test)]
use std::cell::Cell;
use std::path::PathBuf;

use acacia_asset::Sha256Digest;
use acacia_core::AssetId;
use acacia_import::ProjectImportService;

use crate::{EditorHistoryReplay, EditorTransactionId};

use super::EditorProjectError;
use super::paths::{apply_asset_file_moves, write_project_file_atomically};

#[cfg(test)]
thread_local! {
    static REPLAY_FILE_WRITES: Cell<usize> = const { Cell::new(0) };
    static REPLAY_GENERATION_SWITCHES: Cell<usize> = const { Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_replay_counts() {
    REPLAY_FILE_WRITES.with(|count| count.set(0));
    REPLAY_GENERATION_SWITCHES.with(|count| count.set(0));
}

#[cfg(test)]
pub(crate) fn replay_counts() -> (usize, usize) {
    (
        REPLAY_FILE_WRITES.with(Cell::get),
        REPLAY_GENERATION_SWITCHES.with(Cell::get),
    )
}

#[cfg(test)]
fn record_replay_file_write() {
    REPLAY_FILE_WRITES.with(|count| count.set(count.get() + 1));
}

#[cfg(test)]
fn record_replay_generation_switch() {
    REPLAY_GENERATION_SWITCHES.with(|count| count.set(count.get() + 1));
}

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
            || self
                .rewrites
                .iter()
                .any(|rewrite| rewrite.before_bytes.as_deref() != Some(rewrite.after_bytes.as_slice()))
    }

    /// Whether this operation only rewrites existing files in place, with no
    /// file moves, creations, deletions, or metadata-only registry transitions.
    pub(crate) fn is_pure_rewrite(&self) -> bool {
        self.moves.is_empty()
            && !self.rewrites.is_empty()
            && self.rewrites.iter().all(|rewrite| rewrite.before_bytes.is_some())
    }

    /// Whether `incoming` can coalesce onto this pure-rewrite run without
    /// crossing a barrier, generation gap, or external edit to a touched file.
    pub(crate) fn can_coalesce_rewrite(&self, incoming: &Self) -> bool {
        if !self.moves.is_empty()
            || !incoming.moves.is_empty()
            || !self.rewrites.iter().all(|rewrite| rewrite.before_bytes.is_some())
            || !incoming.rewrites.iter().all(|rewrite| rewrite.before_bytes.is_some())
            || self.project_dir != incoming.project_dir
            || self.after_generation_sha256 != incoming.before_generation_sha256
        {
            return false;
        }
        let no_duplicate_targets = incoming.rewrites.iter().enumerate().all(|(index, rewrite)| {
            incoming.rewrites[..index]
                .iter()
                .all(|earlier| earlier.file != rewrite.file)
        });
        if !no_duplicate_targets {
            return false;
        }
        incoming.rewrites.iter().all(|next| {
            self.rewrites
                .iter()
                .find(|existing| existing.file == next.file)
                .is_none_or(|existing| next.before_bytes.as_deref() == Some(existing.after_bytes.as_slice()))
        })
    }

    /// Fold `incoming` into this pure-rewrite run, keeping each touched file's
    /// first "before" bytes and latest "after" bytes and dropping any file
    /// whose final bytes match its first "before" bytes.
    pub(crate) fn coalesce_rewrite(&mut self, incoming: Self) {
        debug_assert!(self.can_coalesce_rewrite(&incoming));
        self.after_generation_sha256 = incoming.after_generation_sha256;
        for next in incoming.rewrites {
            if let Some(index) = self.rewrites.iter().position(|existing| existing.file == next.file) {
                let existing = &mut self.rewrites[index];
                existing.reimport_file = next.reimport_file;
                existing.asset_id = next.asset_id;
                existing.after_bytes = next.after_bytes;
                if existing.before_bytes.as_deref() == Some(existing.after_bytes.as_slice()) {
                    self.rewrites.remove(index);
                }
            } else if next.before_bytes.as_deref() != Some(next.after_bytes.as_slice()) {
                self.rewrites.push(next);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn retained_byte_copies(&self) -> usize {
        self.rewrites
            .iter()
            .map(|rewrite| usize::from(rewrite.before_bytes.is_some()) + 1)
            .sum()
    }

    /// The bytes of the files it keeps to undo and redo from.
    pub(crate) fn retained_bytes(&self) -> usize {
        self.rewrites
            .iter()
            .map(|rewrite| rewrite.before_bytes.as_ref().map_or(0, Vec::len) + rewrite.after_bytes.len())
            .sum()
    }

    pub fn undo(&self, import_service: &ProjectImportService) -> Result<EditorHistoryReplay, EditorProjectError> {
        self.replay(import_service, true)
    }

    pub fn redo(&self, import_service: &ProjectImportService) -> Result<EditorHistoryReplay, EditorProjectError> {
        self.replay(import_service, false)
    }

    /// Replay the operation in one direction as a whole. When a move, a
    /// write or the import generation's activation fails, every file the
    /// replay already moved or wrote goes back to what it held, so the
    /// project stays as it was and the replay can run again once the cause
    /// is gone.
    fn replay(
        &self,
        import_service: &ProjectImportService,
        undo: bool,
    ) -> Result<EditorHistoryReplay, EditorProjectError> {
        self.validate_import_service(import_service)?;
        self.require_rewrite_sources(undo)?;
        let (from_generation, to_generation) = if undo {
            (&self.after_generation_sha256, &self.before_generation_sha256)
        } else {
            (&self.before_generation_sha256, &self.after_generation_sha256)
        };
        let activation = import_service.prepare_generation_activation(from_generation, to_generation)?;
        let head_path = activation.head_path();
        let moves: Vec<AssetFileMove> = if undo {
            self.moves.iter().rev().cloned().map(AssetFileMove::reversed).collect()
        } else {
            self.moves.clone()
        };
        apply_asset_file_moves(moves.iter().cloned())?;
        let mut written = Vec::with_capacity(self.rewrites.len());
        let replayed = self
            .rewrites
            .iter()
            .try_for_each(|rewrite| -> Result<(), EditorProjectError> {
                let (file, contents, held) = if undo {
                    (
                        self.rewrite_undo_path(&rewrite.file),
                        rewrite.before_bytes.as_deref(),
                        Some(rewrite.after_bytes.as_slice()),
                    )
                } else {
                    (
                        rewrite.file.clone(),
                        Some(rewrite.after_bytes.as_slice()),
                        rewrite.before_bytes.as_deref(),
                    )
                };
                set_project_file(Some(&self.project_dir), &file, contents)?;
                written.push((file, held));
                Ok(())
            })
            .and_then(|()| {
                activation
                    .commit()
                    .map(|_| {
                        #[cfg(test)]
                        record_replay_generation_switch();
                    })
                    .map_err(EditorProjectError::from)
            });
        if let Err(error) = replayed {
            return Err(take_back_files(error, Some(&self.project_dir), &written, &moves));
        }
        Ok(self.replay_metadata(undo, head_path))
    }

    /// Refuse a replay before it moves or writes anything when a file it
    /// rewrites no longer holds what the other direction left there.
    fn require_rewrite_sources(&self, undo: bool) -> Result<(), EditorProjectError> {
        for rewrite in &self.rewrites {
            if undo {
                require_unchanged(&rewrite.file, Some(&rewrite.after_bytes))?;
            } else {
                require_unchanged(&self.rewrite_undo_path(&rewrite.file), rewrite.before_bytes.as_deref())?;
            }
        }
        Ok(())
    }

    fn validate_import_service(&self, import_service: &ProjectImportService) -> Result<(), EditorProjectError> {
        let project_dir = self.project_dir.canonicalize()?;
        if project_dir != import_service.project_root() {
            return Err(EditorProjectError::InvalidPath(self.project_dir.display().to_string()));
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

/// Take back the files of an edit that failed with `cause`: each of
/// `written` holds what it is paired with again, and each of `moves` goes
/// back. Answers `cause`, which also names every file that could not be put
/// back and so stays as the edit left it.
pub(super) fn take_back_files(
    cause: EditorProjectError,
    project_dir: Option<&std::path::Path>,
    written: &[(PathBuf, Option<&[u8]>)],
    moves: &[AssetFileMove],
) -> EditorProjectError {
    let mut left = Vec::new();
    for (file, held) in written.iter().rev() {
        if let Err(error) = set_project_file(project_dir, file, *held) {
            left.push(format!("{} still holds the edit: {error}", file.display()));
        }
    }
    for AssetFileMove { from, to } in moves.iter().rev() {
        if let Err(error) = std::fs::rename(to, from) {
            left.push(format!("{} is still at {}: {error}", from.display(), to.display()));
        }
    }
    if left.is_empty() {
        cause
    } else {
        EditorProjectError::IO(std::io::Error::other(format!("{cause}; {}", left.join("; "))))
    }
}

/// Leave `file` holding `contents`, or remove it for `None`. When removing a
/// file inside `<project_dir>/assets`, also prune empty subdirectories
/// strictly beneath `<project_dir>/assets` without removing `assets/` itself.
fn set_project_file(
    project_dir: Option<&std::path::Path>,
    file: &std::path::Path,
    contents: Option<&[u8]>,
) -> Result<(), EditorProjectError> {
    match contents {
        Some(bytes) => {
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent)?;
            }
            write_project_file_atomically(file, bytes)?;
            #[cfg(test)]
            record_replay_file_write();
            Ok(())
        }
        None => {
            std::fs::remove_file(file)?;
            if let Some(project_dir) = project_dir {
                prune_empty_dirs_inside_assets(project_dir, file);
            }
            Ok(())
        }
    }
}

fn prune_empty_dirs_inside_assets(project_dir: &std::path::Path, removed_file: &std::path::Path) {
    let Ok(assets_root) = std::fs::canonicalize(project_dir.join("assets")) else {
        return;
    };
    let mut current = removed_file.parent().and_then(|dir| std::fs::canonicalize(dir).ok());
    while let Some(dir) = current {
        if dir == assets_root || !dir.starts_with(&assets_root) {
            break;
        }
        if std::fs::remove_dir(&dir).is_err() {
            break;
        }
        current = dir.parent().map(std::path::Path::to_path_buf);
    }
}

/// Refuses a replay when `file` no longer holds the bytes this operation left
/// or found there, or for `None`, when a file this operation created has
/// appeared again: writing it would overwrite an edit made outside the
/// editor.
fn require_unchanged(file: &std::path::Path, expected: Option<&[u8]>) -> Result<(), EditorProjectError> {
    let current = match std::fs::read(file) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    if current.as_deref() == expected {
        Ok(())
    } else {
        Err(EditorProjectError::ExternalAssetChange(file.display().to_string()))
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
    /// The bytes of the files it keeps to undo and redo from.
    pub(crate) fn retained_bytes(&self) -> usize {
        self.before_bytes.len()
            + self.after_bytes.len()
            + self
                .related
                .iter()
                .map(|change| {
                    let kept = |bytes: &Option<Vec<u8>>| bytes.as_ref().map_or(0, Vec::len);
                    kept(&change.before) + kept(&change.after)
                })
                .sum::<usize>()
    }

    pub fn has_effect(&self) -> bool {
        self.created
            || self.before_bytes != self.after_bytes
            || self.related.iter().any(|change| change.before != change.after)
    }
    fn replay(&self, reverse: bool) -> Result<EditorHistoryReplay, EditorProjectError> {
        let changes = self.changes();
        acacia_project::classification::apply_changes(&changes, reverse).map_err(|error| {
            EditorProjectError::InvalidSettingsFieldValue {
                field: self.file.display().to_string(),
                message: error.to_string(),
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
