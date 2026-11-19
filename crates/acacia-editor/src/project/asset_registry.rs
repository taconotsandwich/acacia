use std::ops::Range;
use std::path::Path;

use acacia_asset::{AssetRegistry, ProjectImportStore, ProjectImportWrite, Sha256Digest};
use acacia_core::AssetId;
use acacia_import::ProjectImportService;

use crate::state::{AssetEntry, EditorState};

use super::paths::{
    apply_asset_file_moves, editor_asset_trash_file, existing_project_relative_file,
    normalize_asset_file_name, normalize_asset_labels, normalize_asset_path,
    open_project_dir_from_state, parse_asset_id, source_path_from_registry_path,
    writable_project_relative_file, write_project_file_atomically,
};
use super::scripts::normalize_script_class_name;
use super::{
    AssetFileMove, AssetFileRewrite, AssetFilesystemOperation, AssetLifecycleScan,
    EditorProjectError, asset_entries_from_store, asset_entry_from_registry_entry,
    begin_journaled_asset_write, commit_project_asset_write, committed_generation,
    import_project_asset_sources, load_asset_registry_with_scan, load_data_asset_manifest,
    refresh_data_asset_type_names, stale_source_paths_from_assets,
    validate_asset_registry_for_project,
};

#[path = "asset_registry/csharp_rename.rs"]
mod csharp_rename;

use csharp_rename::{
    is_csharp_source_move, prepare_script_class_rename, report_script_rename_outcome,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectAssetRefreshMode {
    ScanOnly,
    ImportStale,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProjectAssetRefreshOptions {
    pub mode: ProjectAssetRefreshMode,
}

impl ProjectAssetRefreshOptions {
    pub fn scan_only() -> Self {
        Self {
            mode: ProjectAssetRefreshMode::ScanOnly,
        }
    }

    pub fn import_stale() -> Self {
        Self {
            mode: ProjectAssetRefreshMode::ImportStale,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectAssetRefreshOutcome {
    pub asset_count: usize,
    pub stale_count: usize,
    pub imported_count: usize,
}

pub fn refresh_project_assets(
    service: &ProjectImportService,
    state: &mut EditorState,
) -> Result<ProjectAssetRefreshOutcome, EditorProjectError> {
    refresh_project_assets_with_options(service, state, ProjectAssetRefreshOptions::scan_only())
}

pub fn refresh_project_assets_with_options(
    service: &ProjectImportService,
    state: &mut EditorState,
    options: ProjectAssetRefreshOptions,
) -> Result<ProjectAssetRefreshOutcome, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let assets = load_asset_registry_with_scan(service, &project_dir, AssetLifecycleScan::Full)?;
    let stale_source_paths = stale_source_paths_from_assets(&assets);
    let stale_count = stale_source_paths.len();
    state.set_assets(assets);
    refresh_data_asset_type_names(state, &project_dir);

    let imported_count = match options.mode {
        ProjectAssetRefreshMode::ScanOnly => 0,
        ProjectAssetRefreshMode::ImportStale => {
            import_project_asset_sources(service, state, stale_source_paths)?.len()
        }
    };
    let asset_count = state.snapshot().assets.len();

    match options.mode {
        ProjectAssetRefreshMode::ScanOnly => {
            state.report_info("Asset registry refreshed.", "assets");
        }
        ProjectAssetRefreshMode::ImportStale if imported_count == 0 => {
            state.report_info(
                "Asset registry refreshed; no stale assets to reimport.",
                "assets",
            );
        }
        ProjectAssetRefreshMode::ImportStale => {
            state.report_info(
                format!("Asset registry refreshed and reimported {imported_count} stale assets."),
                "assets",
            );
        }
    }

    Ok(ProjectAssetRefreshOutcome {
        asset_count,
        stale_count,
        imported_count,
    })
}

/// Re-read the registry for a filesystem change the watcher saw. Nobody asked
/// for it, so the undo history loses only the steps that would put back what
/// the rescan replaced; only a refresh the user invokes ends it. The recorded
/// asset file operations replay from `asset_replays_from`.
pub fn rescan_project_assets(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_replays_from: Option<&Sha256Digest>,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let assets = load_asset_registry_with_scan(service, &project_dir, AssetLifecycleScan::Full)?;
    let generation = import_generation(&project_dir)?;
    state.set_refreshed_assets(
        assets,
        asset_replays_stranded(generation.as_ref(), asset_replays_from),
    );
    refresh_data_asset_type_names(state, &project_dir);
    state.report_info("Asset registry refreshed.", "assets");
    Ok(())
}

/// Refresh managed importer outputs and asset rows after a successful script
/// build. Only managed sources are checked for reimport; a full stale scan of
/// unrelated assets can block large projects unnecessarily. The undo history
/// loses only the steps that would put back what the refresh replaced. The
/// recorded asset file operations replay from `asset_replays_from`.
pub fn refresh_project_assets_after_script_build(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_replays_from: Option<&Sha256Digest>,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    super::managed_importers::refresh_managed_importers(service, &project_dir)?;
    let assets = load_asset_registry_with_scan(service, &project_dir, AssetLifecycleScan::Fast)?;
    let generation = import_generation(&project_dir)?;
    state.set_refreshed_assets(
        assets,
        asset_replays_stranded(generation.as_ref(), asset_replays_from),
    );
    refresh_data_asset_type_names(state, &project_dir);
    Ok(())
}

/// Whether asset file operations that replay from `replays_from` never can
/// again: undo and redo require the project's import generation, `generation`,
/// to be the one they replay from, and something else published another.
pub(crate) fn asset_replays_stranded(
    generation: Option<&Sha256Digest>,
    replays_from: Option<&Sha256Digest>,
) -> bool {
    replays_from.is_some_and(|replays_from| generation != Some(replays_from))
}

/// The import generation the project's store holds, if it has one yet.
pub(crate) fn import_generation(
    project_dir: &Path,
) -> Result<Option<Sha256Digest>, EditorProjectError> {
    Ok(ProjectImportStore::open(project_dir)?
        .generation_sha256()
        .cloned())
}

pub fn register_project_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    path: &str,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let relative_path = normalize_asset_path(path)?;
    let mut write = ProjectImportStore::begin_write(&project_dir)?;
    super::asset_lifecycle::register_project_source_asset(
        service,
        write.registry_mut(),
        &relative_path,
        acacia_asset::asset_type_for_path(&relative_path),
    )?;
    let store = commit_project_asset_write(service, write)?;
    state.set_assets(asset_entries_from_store(
        service,
        &project_dir,
        &store,
        AssetLifecycleScan::Fast,
    )?);
    state.report_info(format!("Registered asset {relative_path}"), "assets");
    Ok(())
}

pub fn get_project_asset_by_path(
    service: &ProjectImportService,
    state: &EditorState,
    path: &str,
) -> Result<Option<AssetEntry>, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let relative_path = normalize_asset_path(path)?;
    let store = ProjectImportStore::open(&project_dir)?;
    let data_manifest = load_data_asset_manifest(&project_dir);
    store
        .registry()
        .lookup_by_path(&relative_path)
        .cloned()
        .map(|entry| {
            asset_entry_from_registry_entry(
                service,
                &project_dir,
                &store,
                &entry,
                &data_manifest,
                AssetLifecycleScan::Fast,
            )
        })
        .transpose()
}

pub fn rename_project_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    new_name: &str,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let write = ProjectImportStore::begin_write(&project_dir)?;
    let id = parse_asset_id(asset_id)?;
    let target_path = renamed_asset_target(write.registry(), id, asset_id, new_name)?;
    move_project_asset_with_write(service, state, &project_dir, write, id, &target_path)
}

pub fn rename_project_asset_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    new_name: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let (write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
    let id = parse_asset_id(asset_id)?;
    let target_path = renamed_asset_target(write.registry(), id, asset_id, new_name)?;
    move_project_asset_journaled_with_write(
        service,
        state,
        &project_dir,
        write,
        before_generation_sha256,
        id,
        &target_path,
    )
}

pub fn move_project_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    target_path: &str,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let write = ProjectImportStore::begin_write(&project_dir)?;
    let id = parse_asset_id(asset_id)?;
    let target_path = normalize_asset_path(target_path)?;
    move_project_asset_with_write(service, state, &project_dir, write, id, &target_path)
}

fn move_project_asset_with_write(
    service: &ProjectImportService,
    state: &mut EditorState,
    project_dir: &Path,
    mut write: ProjectImportWrite,
    id: AssetId,
    target_path: &str,
) -> Result<(), EditorProjectError> {
    let registry = write.registry_mut();
    let source_path = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(id.to_string()))?
        .path()
        .to_owned();
    let source_file_path = source_path_from_registry_path(&source_path);
    if source_file_path == target_path {
        state.report_info(format!("Asset already at {target_path}"), "assets");
        return Ok(());
    }

    retarget_project_source(registry, id, target_path)?;
    validate_asset_registry_for_project(service, registry)?;
    let (_, source_file) = existing_project_relative_file(project_dir, &source_file_path)?;
    let (_, target_file) = writable_project_relative_file(project_dir, target_path)?;
    if target_file.exists() {
        return Err(EditorProjectError::AssetPathExists(target_path.to_owned()));
    }
    let script_rename = prepare_script_class_rename(
        id,
        &source_file_path,
        target_path,
        &source_file,
        &target_file,
    )?;
    if let Some(parent) = target_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::rename(&source_file, &target_file)?;
    if let Some(rewrite) = &script_rename.rewrite {
        write_project_file_atomically(&rewrite.file, &rewrite.after_bytes)?;
    }

    let store = commit_project_asset_write(service, write)?;
    state.set_assets(asset_entries_from_store(
        service,
        project_dir,
        &store,
        AssetLifecycleScan::Fast,
    )?);
    state.report_info(format!("Moved asset to {target_path}"), "assets");
    report_script_rename_outcome(state, &script_rename);
    if is_csharp_source_move(&source_file_path, target_path) {
        state.mark_scripts_dirty();
    }
    Ok(())
}

pub fn move_project_asset_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    target_path: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let (write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
    let id = parse_asset_id(asset_id)?;
    let target_path = normalize_asset_path(target_path)?;
    move_project_asset_journaled_with_write(
        service,
        state,
        &project_dir,
        write,
        before_generation_sha256,
        id,
        &target_path,
    )
}

fn move_project_asset_journaled_with_write(
    service: &ProjectImportService,
    state: &mut EditorState,
    project_dir: &Path,
    mut write: ProjectImportWrite,
    before_generation_sha256: acacia_asset::Sha256Digest,
    id: AssetId,
    target_path: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let registry = write.registry_mut();
    let source_path = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(id.to_string()))?
        .path()
        .to_owned();
    let source_file_path = source_path_from_registry_path(&source_path);
    if source_file_path == target_path {
        state.report_info(format!("Asset already at {target_path}"), "assets");
        return Ok(AssetFilesystemOperation {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Move asset {source_file_path}"),
            project_dir: project_dir.to_path_buf(),
            before_generation_sha256: before_generation_sha256.clone(),
            after_generation_sha256: before_generation_sha256,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    retarget_project_source(registry, id, target_path)?;
    validate_asset_registry_for_project(service, registry)?;
    let (_, source_file) = existing_project_relative_file(project_dir, &source_file_path)?;
    let (_, target_file) = writable_project_relative_file(project_dir, target_path)?;
    if target_file.exists() {
        return Err(EditorProjectError::AssetPathExists(target_path.to_owned()));
    }
    let script_rename = prepare_script_class_rename(
        id,
        &source_file_path,
        target_path,
        &source_file,
        &target_file,
    )?;
    let file_move = AssetFileMove {
        from: source_file.clone(),
        to: target_file.clone(),
    };
    apply_asset_file_moves([file_move.clone()])?;
    if let Some(rewrite) = &script_rename.rewrite {
        write_project_file_atomically(&rewrite.file, &rewrite.after_bytes)?;
    }

    let store = commit_project_asset_write(service, write)?;
    let after_generation_sha256 = committed_generation(&store)?;
    let transaction_id = state.record_asset_filesystem_edit(
        format!("Move asset {source_file_path}"),
        asset_entries_from_store(service, project_dir, &store, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Moved asset to {target_path}"), "assets");
    report_script_rename_outcome(state, &script_rename);
    if is_csharp_source_move(&source_file_path, target_path) {
        state.mark_scripts_dirty();
    }

    Ok(AssetFilesystemOperation {
        transaction_id,
        label: format!("Move asset {source_file_path}"),
        project_dir: project_dir.to_path_buf(),
        before_generation_sha256,
        after_generation_sha256,
        moves: vec![file_move],
        rewrites: script_rename.rewrite.into_iter().collect(),
    })
}

fn renamed_asset_target(
    registry: &AssetRegistry,
    id: AssetId,
    asset_id: &str,
    new_name: &str,
) -> Result<String, EditorProjectError> {
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let new_name = normalize_asset_file_name(new_name)?;
    Ok(Path::new(entry.path())
        .parent()
        .and_then(Path::to_str)
        .filter(|parent| !parent.is_empty())
        .map(|parent| format!("{}/{}", parent.replace('\\', "/"), new_name))
        .unwrap_or(new_name))
}

fn retarget_project_source(
    registry: &mut acacia_asset::AssetRegistry,
    id: acacia_core::AssetId,
    target_path: &str,
) -> Result<(), EditorProjectError> {
    match registry.retarget_project_source(id, target_path) {
        Ok(()) => Ok(()),
        Err(acacia_asset::AssetRegistryError::Duplicate(path)) => {
            Err(EditorProjectError::AssetPathExists(path))
        }
        Err(error) => Err(error.into()),
    }
}

pub fn set_project_asset_labels(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    labels: Vec<String>,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let mut write = ProjectImportStore::begin_write(&project_dir)?;
    let registry = write.registry_mut();
    let id = parse_asset_id(asset_id)?;
    if registry.lookup(id).is_none() {
        return Err(EditorProjectError::AssetNotFound(asset_id.to_string()));
    }
    registry.replace_labels(id, normalize_asset_labels(labels))?;
    let store = commit_project_asset_write(service, write)?;
    let _ = state.replace_assets_undoable(
        format!("Set labels for asset {asset_id}"),
        asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Updated labels for asset {asset_id}"), "assets");
    Ok(())
}

pub fn delete_project_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let mut write = ProjectImportStore::begin_write(&project_dir)?;
    let registry = write.registry_mut();
    let id = parse_asset_id(asset_id)?;
    let removed_entry = registry
        .remove_source_or_subasset(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    if removed_entry.path() == source_path_from_registry_path(removed_entry.path())
        && let Ok((_, asset_file)) =
            existing_project_relative_file(&project_dir, removed_entry.path())
        && asset_file.is_file()
    {
        std::fs::remove_file(asset_file)?;
    }

    let store = commit_project_asset_write(service, write)?;
    state.set_assets(asset_entries_from_store(
        service,
        &project_dir,
        &store,
        AssetLifecycleScan::Fast,
    )?);
    state.report_info(format!("Removed asset {asset_id}"), "assets");
    Ok(())
}

pub fn delete_project_asset_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let (mut write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
    let registry = write.registry_mut();
    let id = parse_asset_id(asset_id)?;
    let removed_entry = registry
        .remove_source_or_subasset(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let mut moves = Vec::new();
    if removed_entry.path() == source_path_from_registry_path(removed_entry.path())
        && let Ok((_, asset_file)) =
            existing_project_relative_file(&project_dir, removed_entry.path())
        && asset_file.is_file()
    {
        let trash_file = editor_asset_trash_file(&project_dir, &removed_entry);
        moves.push(AssetFileMove {
            from: asset_file,
            to: trash_file,
        });
    }
    apply_asset_file_moves(moves.clone())?;

    let store = commit_project_asset_write(service, write)?;
    let after_generation_sha256 = committed_generation(&store)?;
    let transaction_id = state.record_asset_filesystem_edit(
        format!("Delete asset {asset_id}"),
        asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Removed asset {asset_id}"), "assets");

    Ok(AssetFilesystemOperation {
        transaction_id,
        label: format!("Delete asset {asset_id}"),
        project_dir,
        before_generation_sha256,
        after_generation_sha256,
        moves,
        rewrites: Vec::new(),
    })
}
