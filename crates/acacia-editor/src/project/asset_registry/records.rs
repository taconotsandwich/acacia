//! Undo steps for asset edits other code already made to the project's
//! files. A record brings the registry to the edit and journals the step
//! the editor's own edit of that kind leaves, and refuses an edit the disk
//! does not hold or the registry already shows.

use acacia_asset::hash_bytes;
use acacia_import::ProjectImportService;
use acacia_paths::project_relative::writable_project_relative_file;

use crate::asset_tree::asset_path_in_folder;
use crate::state::EditorState;

use super::csharp_rename::is_csharp_source_move;
use super::{
    AssetFileMove, AssetFilesystemOperation, EditorProjectError, asset_entries_after_edit, begin_journaled_asset_write,
    commit_project_asset_write, committed_generation, editor_asset_trash_file, normalize_asset_labels,
    normalize_asset_path, open_project_dir_from_state, other_file_stands_at, parse_asset_id, renamed_asset_target,
    retarget_project_source, source_path_from_registry_path, validate_asset_registry_for_project,
    write_project_file_atomically,
};

/// Why an asset edit handed to Record is not one the project holds.
#[derive(Debug, thiserror::Error)]
pub enum UnappliedAssetEdit {
    #[error("asset '{asset}' is registered at '{found}', not at '{expected}'")]
    RegisteredElsewhere {
        asset: String,
        expected: String,
        found: String,
    },

    #[error("no file is at '{0}'")]
    FileMissing(String),

    #[error("a file is still at '{0}'")]
    FileStillThere(String),

    #[error("asset '{0}' is part of the source of another asset")]
    Subasset(String),

    #[error("the previous bytes of '{0}' are not the source the editor imported")]
    BytesNotImported(String),

    #[error("asset '{0}' does not hold the previous labels")]
    LabelsNotHeld(String),

    #[error("'{0}' is already imported")]
    AlreadyImported(String),

    #[error("asset '{0}' is not out of date")]
    NotStale(String),
}

/// Where a recorded edit took the source of an asset.
#[derive(Clone, Copy, Debug)]
pub(crate) enum RecordedAssetPlace<'a> {
    /// Another file name, in the folder it is in.
    Name { previous: &'a str, new: &'a str },
    /// Another folder, in the spelling the folder commands take, under the
    /// file name it has.
    Folder { previous: &'a str, new: &'a str },
}

/// Record that other code moved the source of `asset_id` to `place` as one
/// undo step labelled `label`: the registry follows the file, undo moves
/// the file back and redo moves it again. A place the asset is at already
/// records no step.
pub(crate) fn record_moved_asset_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    place: RecordedAssetPlace<'_>,
    label: String,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let (mut write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
    let id = parse_asset_id(asset_id)?;
    let registry = write.registry_mut();
    let found = registered_source(registry, id, asset_id)?;
    let (expected, target) = match place {
        RecordedAssetPlace::Name { previous, new } => (
            renamed_asset_target(registry, id, asset_id, previous)?,
            renamed_asset_target(registry, id, asset_id, new)?,
        ),
        RecordedAssetPlace::Folder { previous, new } => (
            normalize_asset_path(&asset_path_in_folder(&found, previous))?,
            normalize_asset_path(&asset_path_in_folder(&found, new))?,
        ),
    };
    if found != expected {
        return Err(UnappliedAssetEdit::RegisteredElsewhere {
            asset: asset_id.to_string(),
            expected,
            found,
        }
        .into());
    }
    if expected == target {
        return Ok(AssetFilesystemOperation::unchanged(
            label,
            project_dir,
            before_generation_sha256,
        ));
    }
    let (_, target_file) = writable_project_relative_file(&project_dir, &target)?;
    let (_, source_file) = writable_project_relative_file(&project_dir, &expected)?;
    if !target_file.is_file() || !other_file_stands_at(&source_file, &target_file)? {
        return Err(UnappliedAssetEdit::FileMissing(target).into());
    }
    if other_file_stands_at(&target_file, &source_file)? {
        return Err(UnappliedAssetEdit::FileStillThere(expected).into());
    }
    retarget_project_source(registry, id, &target)?;
    validate_asset_registry_for_project(service, registry)?;

    let store = commit_project_asset_write(service, write)?;
    let after_generation_sha256 = committed_generation(&store)?;
    let assets = asset_entries_after_edit(service, state, &project_dir, &store);
    let transaction_id = state.record_asset_filesystem_edit(label.clone(), assets);
    if is_csharp_source_move(&expected, &target) {
        state.mark_scripts_dirty();
    }
    Ok(AssetFilesystemOperation {
        transaction_id,
        label,
        project_dir,
        before_generation_sha256,
        after_generation_sha256,
        moves: vec![AssetFileMove {
            from: source_file,
            to: target_file,
        }],
        rewrites: Vec::new(),
    })
}

/// Record that other code deleted the source of `asset_id`, which was at
/// `path` and held `bytes`, as one undo step labelled `label`: the asset
/// leaves the registry and `bytes` go to the editor trash, from where undo
/// puts the file back. `bytes` must be the source the editor imported, so
/// an asset it never imported is refused.
pub(crate) fn record_deleted_asset_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    path: &str,
    bytes: &[u8],
    label: String,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let (mut write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
    let id = parse_asset_id(asset_id)?;
    let expected = normalize_asset_path(path)?;
    let found = registered_source(write.registry(), id, asset_id)?;
    if found != expected {
        return Err(UnappliedAssetEdit::RegisteredElsewhere {
            asset: asset_id.to_string(),
            expected,
            found,
        }
        .into());
    }
    let (_, asset_file) = writable_project_relative_file(&project_dir, &expected)?;
    if asset_file.exists() {
        return Err(UnappliedAssetEdit::FileStillThere(expected).into());
    }
    let imported = write
        .manifest(service.target())
        .and_then(|manifest| manifest.record_for_output(id))
        .map(|record| record.action.primary().content_sha256());
    if imported.is_none_or(|imported| *imported != hash_bytes(bytes)) {
        return Err(UnappliedAssetEdit::BytesNotImported(expected).into());
    }
    let removed = write
        .registry_mut()
        .remove_source_or_subasset(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let trash_file = editor_asset_trash_file(&project_dir, &removed);
    if trash_file.exists() {
        return Err(EditorProjectError::AssetPathExists(trash_file.display().to_string()));
    }
    if let Some(parent) = trash_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    write_project_file_atomically(&trash_file, bytes)?;

    let store = match commit_project_asset_write(service, write) {
        Ok(store) => store,
        Err(error) => {
            let _ = std::fs::remove_file(&trash_file);
            return Err(error);
        }
    };
    let after_generation_sha256 = committed_generation(&store)?;
    let assets = asset_entries_after_edit(service, state, &project_dir, &store);
    let transaction_id = state.record_asset_filesystem_edit(label.clone(), assets);
    Ok(AssetFilesystemOperation {
        transaction_id,
        label,
        project_dir,
        before_generation_sha256,
        after_generation_sha256,
        moves: vec![AssetFileMove {
            from: asset_file,
            to: trash_file,
        }],
        rewrites: Vec::new(),
    })
}

/// Refuse recorded labels of `asset_id` unless the registry holds
/// `previous`, the labels the edit replaces.
pub(crate) fn require_asset_labels(
    state: &EditorState,
    asset_id: &str,
    previous: Vec<String>,
) -> Result<(), EditorProjectError> {
    let (write, _) = begin_journaled_asset_write(&open_project_dir_from_state(state)?)?;
    let entry = write
        .registry()
        .lookup(parse_asset_id(asset_id)?)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    if entry.labels() == normalize_asset_labels(previous) {
        Ok(())
    } else {
        Err(UnappliedAssetEdit::LabelsNotHeld(asset_id.to_string()).into())
    }
}

/// Refuse a recorded import of the source at `path` when the registry
/// holds that source already.
pub(crate) fn require_unregistered_source(state: &EditorState, path: &str) -> Result<(), EditorProjectError> {
    let source = normalize_asset_path(&source_path_from_registry_path(path))?;
    let (write, _) = begin_journaled_asset_write(&open_project_dir_from_state(state)?)?;
    if write.registry().lookup_by_path(&source).is_some() {
        return Err(UnappliedAssetEdit::AlreadyImported(source).into());
    }
    Ok(())
}

/// Refuse a recorded reimport of `asset_id` while its import is of its
/// source as that is.
pub(crate) fn require_stale_asset(service: &ProjectImportService, asset_id: &str) -> Result<(), EditorProjectError> {
    let id = parse_asset_id(asset_id)?;
    let mut transaction = service.begin()?;
    if transaction.registry().lookup(id).is_none() {
        return Err(EditorProjectError::AssetNotFound(asset_id.to_string()));
    }
    if transaction.stale_assets()?.contains(&id) {
        Ok(())
    } else {
        Err(UnappliedAssetEdit::NotStale(asset_id.to_string()).into())
    }
}

/// The path the registry holds for the source `id`. A subasset has no file
/// of its own for an edit to have moved or deleted.
fn registered_source(
    registry: &acacia_asset::AssetRegistry,
    id: acacia_core::AssetId,
    asset_id: &str,
) -> Result<String, EditorProjectError> {
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    if entry.path() != source_path_from_registry_path(entry.path()) {
        return Err(UnappliedAssetEdit::Subasset(asset_id.to_string()).into());
    }
    Ok(entry.path().to_owned())
}
