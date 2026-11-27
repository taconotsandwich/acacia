//! An asset's authored source, opened for one journaled edit.

#[path = "asset_document/transaction.rs"]
pub mod transaction;

#[path = "asset_document/sources.rs"]
pub mod sources;

use std::path::{Path, PathBuf};

use acacia_asset::{ProjectImportStore, ProjectImportWrite, Sha256Digest};
use acacia_core::AssetId;
use acacia_import::ProjectImportService;

use crate::state::EditorState;

use super::asset_field_edit::read_data_type_header;
use super::paths::{
    open_project_dir_from_state, parse_asset_id, resolve_asset_source_file,
    source_path_from_registry_path, write_project_file_atomically,
};
use super::{
    AssetFileRewrite, AssetFilesystemOperation, AssetLifecycleScan, EditorProjectError,
    ProjectImportOptions, asset_entries_from_store, begin_journaled_asset_write,
    committed_generation, import_project_file,
};

/// The source of one asset, with the import write lease held until its edited
/// bytes are on disk.
pub struct AssetDocument {
    pub(super) project_dir: PathBuf,
    write: ProjectImportWrite,
    before_generation_sha256: acacia_asset::Sha256Digest,
    id: AssetId,
    pub(super) source_file: PathBuf,
}

impl AssetDocument {
    /// The source of `asset_id` in the open project.
    pub fn open(state: &EditorState, asset_id: &str) -> Result<Self, EditorProjectError> {
        let project_dir = open_project_dir_from_state(state)?;
        let (write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
        let id = parse_asset_id(asset_id)?;
        let entry = write
            .registry()
            .lookup(id)
            .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
        let source_path = source_path_from_registry_path(entry.path());
        let source_file = resolve_asset_source_file(&project_dir, &source_path)?
            .ok_or_else(|| EditorProjectError::NotEditableAsset(asset_id.to_string()))?;
        Ok(Self {
            project_dir,
            write,
            before_generation_sha256,
            id,
            source_file,
        })
    }

    /// The source file.
    pub fn source_file(&self) -> &Path {
        &self.source_file
    }

    /// The `type` header of a `.acaciadata` source, or `None` for any other
    /// file or one without a header.
    pub fn type_header(&self) -> Option<String> {
        let acaciadata = self
            .source_file
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("acaciadata"));
        acaciadata
            .then(|| read_data_type_header(&self.source_file))
            .flatten()
    }

    /// Run `mutate` on the parsed source and journal the rewrite under
    /// `label`: the bytes are written atomically, the asset imports again,
    /// and undo restores them exactly. A `mutate` that leaves the bytes as
    /// they were yields an operation with no effect. With `expected`, the
    /// source must still be the revision the edit was made against.
    pub fn edit(
        self,
        service: &ProjectImportService,
        state: &mut EditorState,
        label: String,
        expected: Option<&acacia_asset::Sha256Digest>,
        mutate: impl FnOnce(&mut toml_edit::DocumentMut) -> Result<(), EditorProjectError>,
    ) -> Result<AssetFilesystemOperation, EditorProjectError> {
        let Self {
            project_dir,
            write,
            before_generation_sha256,
            id,
            source_file,
        } = self;
        let before_bytes = std::fs::read(&source_file)?;
        if expected.is_some_and(|revision| *revision != acacia_asset::hash_bytes(&before_bytes)) {
            return Err(EditorProjectError::ExternalAssetChange(
                source_file.display().to_string(),
            ));
        }
        let invalid = |message: String| EditorProjectError::InvalidAssetSource {
            asset: source_file.display().to_string(),
            message,
        };
        let text = std::str::from_utf8(&before_bytes)
            .map_err(|_| invalid("it is not UTF-8 text".to_string()))?;
        let mut document = text
            .parse::<toml_edit::DocumentMut>()
            .map_err(|error| invalid(error.to_string()))?;

        mutate(&mut document)?;

        let after_bytes = document.to_string().into_bytes();
        if after_bytes == before_bytes {
            return Ok(AssetFilesystemOperation::unchanged(
                label,
                project_dir,
                before_generation_sha256,
            ));
        }

        write_project_file_atomically(&source_file, &after_bytes)?;
        drop(write);
        // Capture the generation for these bytes before a watcher can replay
        // the write. A source that no longer imports stays undoable, and its
        // last imported version stays in use: a failed import commits
        // nothing.
        let imported = import_project_file(service, &source_file, ProjectImportOptions::new(true));
        let store = ProjectImportStore::open(&project_dir)?;
        let after_generation_sha256 = committed_generation(&store)?;
        let transaction_id = state.record_asset_filesystem_edit(
            label.clone(),
            asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast)?,
        );
        state.report_info(format!("{label}."), "assets");
        // The asset's import diagnostic follows what this edit left: the
        // failure, which names the refused field when the importer gave one,
        // or nothing once the source imports again.
        let asset_id = id.to_string();
        match imported {
            Ok(_) => {
                state.clear_asset_import_diagnostics([asset_id.as_str()]);
            }
            Err(failure) => {
                if let Some(asset) = state
                    .assets()
                    .iter()
                    .find(|asset| asset.id == asset_id)
                    .cloned()
                {
                    state.set_asset_import_diagnostic(&asset, &failure);
                }
            }
        }

        Ok(AssetFilesystemOperation {
            transaction_id,
            label,
            project_dir,
            before_generation_sha256,
            after_generation_sha256,
            moves: Vec::new(),
            rewrites: vec![AssetFileRewrite {
                file: source_file.clone(),
                reimport_file: source_file,
                asset_id: id,
                before_bytes: Some(before_bytes),
                after_bytes,
            }],
        })
    }

    /// Replace the source's bytes with what `rewrite` makes of them and
    /// journal it under `label`, reported to `source`: the bytes are written
    /// atomically, the asset imports again, and undo restores them exactly.
    /// A `rewrite` that returns `None` yields an operation with no effect.
    /// `on_failure` says what becomes of a source that no longer imports.
    pub fn rewrite(
        self,
        service: &ProjectImportService,
        state: &mut EditorState,
        label: &str,
        source: &str,
        on_failure: OnImportFailure,
        rewrite: impl FnOnce(&[u8]) -> Result<Option<Vec<u8>>, EditorProjectError>,
    ) -> Result<AssetFilesystemOperation, EditorProjectError> {
        let Self {
            project_dir,
            write,
            before_generation_sha256,
            id,
            source_file,
        } = self;
        let before_bytes = std::fs::read(&source_file)?;
        let Some(after_bytes) = rewrite(&before_bytes)? else {
            return Ok(AssetFilesystemOperation::unchanged(
                label.to_string(),
                project_dir,
                before_generation_sha256,
            ));
        };
        write_project_file_atomically(&source_file, &after_bytes)?;
        drop(write);
        let imported = import_project_file(service, &source_file, ProjectImportOptions::new(true));
        if let Err(error) = imported {
            match on_failure {
                OnImportFailure::Keep => {}
                OnImportFailure::Revert => {
                    write_project_file_atomically(&source_file, &before_bytes)?;
                    return Err(error.into());
                }
                OnImportFailure::RevertAndReimport => {
                    write_project_file_atomically(&source_file, &before_bytes)?;
                    let _ =
                        import_project_file(service, &source_file, ProjectImportOptions::new(true));
                    return Err(error.into());
                }
            }
        }
        let store = ProjectImportStore::open(&project_dir)?;
        let after_generation_sha256 = committed_generation(&store)?;
        let transaction_id = state.record_asset_filesystem_edit(
            label,
            asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast)?,
        );
        state.report_info(format!("{label}."), source);
        Ok(AssetFilesystemOperation {
            transaction_id,
            label: label.to_string(),
            project_dir,
            before_generation_sha256,
            after_generation_sha256,
            moves: Vec::new(),
            rewrites: vec![AssetFileRewrite {
                file: source_file.clone(),
                reimport_file: source_file,
                asset_id: id,
                before_bytes: Some(before_bytes),
                after_bytes,
            }],
        })
    }
}

/// What [`AssetDocument::rewrite`] does with a rewritten source that no
/// longer imports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnImportFailure {
    /// Put the old bytes back and fail the edit.
    Revert,
    /// Put the old bytes back, import them again, and fail the edit.
    RevertAndReimport,
    /// Keep the new bytes: the last imported version stays in use.
    Keep,
}

/// A source rewrite its package wrote and committed through its own import
/// transaction, to be journaled like an [`AssetDocument`] edit.
#[derive(Clone, Debug)]
pub struct SourceRewrite {
    pub label: String,
    pub project_dir: PathBuf,
    pub before_generation: Sha256Digest,
    pub after_generation: Sha256Digest,
    pub file: PathBuf,
    pub asset_id: AssetId,
    /// `None` when the edit created the file.
    pub before_bytes: Option<Vec<u8>>,
    pub after_bytes: Vec<u8>,
}

impl SourceRewrite {
    /// Record the rewrite in the editor history, so undo restores the
    /// bytes and generation before it, and clear the asset's import
    /// diagnostics. Nothing is recorded when this fails.
    pub fn journal(
        &self,
        service: &ProjectImportService,
        state: &mut EditorState,
    ) -> Result<AssetFilesystemOperation, EditorProjectError> {
        let store = ProjectImportStore::open_generation(&self.project_dir, &self.after_generation)?;
        let assets =
            asset_entries_from_store(service, &self.project_dir, &store, AssetLifecycleScan::Fast)?;
        let transaction_id = state.record_asset_filesystem_edit(self.label.clone(), assets);
        state.clear_asset_import_diagnostics([self.asset_id.to_string().as_str()]);
        Ok(AssetFilesystemOperation {
            transaction_id,
            label: self.label.clone(),
            project_dir: self.project_dir.clone(),
            before_generation_sha256: self.before_generation.clone(),
            after_generation_sha256: self.after_generation.clone(),
            moves: Vec::new(),
            rewrites: vec![AssetFileRewrite {
                file: self.file.clone(),
                reimport_file: self.file.clone(),
                asset_id: self.asset_id,
                before_bytes: self.before_bytes.clone(),
                after_bytes: self.after_bytes.clone(),
            }],
        })
    }
}
