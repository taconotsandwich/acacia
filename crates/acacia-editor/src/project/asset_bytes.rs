//! Whole-file asset source access for editor tools: read the source bytes of
//! an asset, and write a project file as one journaled, reimported undo step.

use std::path::Path;

use acacia_asset::ProjectImportStore;
use acacia_core::AssetId;
use acacia_import::ProjectImportService;

use crate::state::{EditorState, EditorStateError, component_descriptor_matches_name};

use super::paths::{
    editor_asset_trash_file, normalize_asset_path, open_project_dir_from_state, parse_asset_id,
    resolve_asset_source_file, source_path_from_registry_path, writable_project_relative_file,
    write_project_file_atomically,
};
use super::{
    AssetFileMove, AssetFileRewrite, AssetFilesystemOperation, AssetLifecycleScan,
    EditorProjectError, ProjectImportOptions, asset_entries_from_store,
    begin_journaled_asset_write, committed_generation, import_project_file,
    load_project_world_file,
};

pub(crate) fn resolve_tilemap3d_data_path(
    state: &EditorState,
    stem: &str,
) -> Result<String, EditorProjectError> {
    if stem.is_empty()
        || !stem
            .chars()
            .all(|character| character.is_alphanumeric() || matches!(character, '-' | '_'))
    {
        return Err(EditorProjectError::InvalidAssetName(stem.to_string()));
    }
    let world = state
        .world_document_path()
        .ok_or(EditorProjectError::TileDataNeedsSavedWorld)?;
    if !world.starts_with("assets/") || world.contains('#') {
        return Err(EditorProjectError::TileDataNeedsSavedWorld);
    }
    let project_dir = open_project_dir_from_state(state)?;
    let (world, persisted) = match load_project_world_file(&project_dir, world) {
        Err(EditorProjectError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(EditorProjectError::TileDataNeedsSavedWorld);
        }
        result => result?,
    };
    if Some(persisted.header.id) != state.world_document_id() {
        return Err(EditorProjectError::TileDataNeedsSavedWorld);
    }
    if !state.component_manifest().is_some_and(|manifest| {
        manifest.components.iter().any(|descriptor| {
            component_descriptor_matches_name(descriptor, "acacia.tilemap.Tilemap3D")
        })
    }) {
        return Err(EditorStateError::UnknownComponent("acacia.tilemap.Tilemap3D".into()).into());
    }
    let folder = world.rsplit_once('/').expect("assets world has a folder").0;
    unique_project_asset_path(state, &format!("{folder}/{stem}.acaciadata"))
}

pub(crate) fn unique_project_asset_path(
    state: &EditorState,
    path: &str,
) -> Result<String, EditorProjectError> {
    let path = normalize_asset_path(path)?;
    let file = Path::new(&path);
    let stem = file
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or_else(|| EditorProjectError::InvalidAssetPath(path.clone()))?;
    let extension = file
        .extension()
        .and_then(|extension| extension.to_str())
        .ok_or_else(|| EditorProjectError::InvalidAssetPath(path.clone()))?;
    let folder = file
        .parent()
        .and_then(|folder| folder.to_str())
        .ok_or_else(|| EditorProjectError::InvalidAssetPath(path.clone()))?;
    let project_dir = open_project_dir_from_state(state)?;
    let assets = state.snapshot().assets;
    for index in 0..=u32::MAX {
        let suffix = if index == 0 {
            String::new()
        } else {
            format!("-{index}")
        };
        let relative = format!("{folder}/{stem}{suffix}.{extension}");
        if assets.iter().any(|asset| asset.path == relative) {
            continue;
        }
        match std::fs::symlink_metadata(project_dir.join(&relative)) {
            Ok(_) => continue,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        writable_project_relative_file(&project_dir, &relative)?;
        return Ok(relative);
    }
    Err(EditorProjectError::AssetPathExists(path))
}

/// The bytes of the source file `asset_id` was imported from, in the project
/// at `project_dir`.
pub fn read_project_asset_bytes(
    project_dir: &Path,
    asset_id: &str,
) -> Result<Vec<u8>, EditorProjectError> {
    if project_dir.as_os_str().is_empty() {
        return Err(EditorProjectError::NoOpenProject);
    }
    let id = parse_asset_id(asset_id)?;
    let store = ProjectImportStore::open(project_dir)?;
    let entry = store
        .registry()
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let source_path = source_path_from_registry_path(entry.path());
    let source_file = resolve_asset_source_file(project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    Ok(std::fs::read(source_file)?)
}

/// The revision of the source file `asset_id` was imported from, in the
/// project at `project_dir`: the digest of its bytes. An edit made against a
/// revision is refused once the file holds another.
pub fn project_asset_source_revision(
    project_dir: &Path,
    asset_id: &str,
) -> Result<acacia_asset::Sha256Digest, EditorProjectError> {
    read_project_asset_bytes(project_dir, asset_id).map(|bytes| acacia_asset::hash_bytes(&bytes))
}

/// Write `bytes` as the whole of the project file at `path` (under `assets/`)
/// and import it, as one undo step labelled `label`. Returns the journal entry
/// and the imported asset's id.
///
/// Replacing a file journals its old and new bytes. Creating one journals a
/// move out of the editor trash, so undo moves the new file into the trash
/// and redo moves it back, the way a deleted asset is restored. Writing the
/// bytes an imported file already holds changes nothing and records no step.
pub fn write_project_asset_bytes_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    path: &str,
    bytes: &[u8],
    label: &str,
) -> Result<(AssetFilesystemOperation, AssetId), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let relative_path = normalize_asset_path(path)?;
    let (_, file) = writable_project_relative_file(&project_dir, &relative_path)?;
    if file.is_dir() {
        return Err(EditorProjectError::InvalidAssetPath(relative_path));
    }

    let (write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
    let before_bytes = match std::fs::read(&file) {
        Ok(before_bytes) => Some(before_bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let unchanged = before_bytes.as_deref() == Some(bytes);
    if let Some(entry) = write
        .registry()
        .lookup_by_path(&relative_path)
        .filter(|_| unchanged)
    {
        let asset_id = entry.id();
        drop(write);
        let operation = AssetFilesystemOperation {
            transaction_id: crate::EditorTransactionId::new(),
            label: label.to_string(),
            project_dir,
            before_generation_sha256: before_generation_sha256.clone(),
            after_generation_sha256: before_generation_sha256,
            moves: Vec::new(),
            rewrites: Vec::new(),
        };
        return Ok((operation, asset_id));
    }

    write_project_file_atomically(&file, bytes)?;
    drop(write);
    let asset_id = match import_project_file(service, &file, ProjectImportOptions::new(true)) {
        Ok(outcome) => outcome.asset_id,
        Err(error) => {
            restore_unimported_file(&file, before_bytes.as_deref())?;
            return Err(error.into());
        }
    };
    let store = ProjectImportStore::open(&project_dir)?;
    let after_generation_sha256 = committed_generation(&store)?;

    let (moves, rewrites) = match before_bytes {
        Some(before_bytes) => (
            Vec::new(),
            vec![AssetFileRewrite {
                file: file.clone(),
                reimport_file: file,
                asset_id,
                before_bytes: Some(before_bytes),
                after_bytes: bytes.to_vec(),
            }],
        ),
        None => {
            let entry = store
                .registry()
                .lookup(asset_id)
                .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
            let trash_file = editor_asset_trash_file(&project_dir, entry);
            (
                vec![AssetFileMove {
                    from: trash_file,
                    to: file,
                }],
                Vec::new(),
            )
        }
    };

    let transaction_id = state.record_asset_filesystem_edit(
        label,
        asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("{label}."), "assets");

    let operation = AssetFilesystemOperation {
        transaction_id,
        label: label.to_string(),
        project_dir,
        before_generation_sha256,
        after_generation_sha256,
        moves,
        rewrites,
    };
    Ok((operation, asset_id))
}

/// Put back what the file held before a write whose import failed: its old
/// bytes, or no file when the write created it.
fn restore_unimported_file(
    file: &Path,
    before_bytes: Option<&[u8]>,
) -> Result<(), EditorProjectError> {
    match before_bytes {
        Some(before_bytes) => write_project_file_atomically(file, before_bytes),
        None => Ok(std::fs::remove_file(file)?),
    }
}
