use std::collections::{BTreeMap, BTreeSet};

use acacia_asset::{AssetKey, ImportTarget, ProjectImportStore, Sha256Digest};
use acacia_core::AssetId;
use acacia_import::{
    ImportBatchCancellation, ImportBatchCompletion, ImportOptions, ImportOutcome, ProjectImportService,
};

use crate::state::EditorState;

use super::EditorProjectError;
use super::asset_lifecycle::{
    AssetLifecycleScan, asset_entries_from_store, import_project_file, load_asset_registry,
    load_asset_registry_with_scan, refresh_data_asset_type_names, stale_source_paths_from_assets,
};
use super::paths::{
    normalize_asset_path, open_project_dir_from_state, parse_asset_id, resolve_asset_source_file,
    source_path_from_registry_path,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectImportOptions {
    pub force: bool,
}

impl ProjectImportOptions {
    pub fn new(force: bool) -> Self {
        Self { force }
    }
}

pub fn import_project_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    path: &str,
    force: bool,
) -> Result<AssetId, EditorProjectError> {
    import_project_asset_with_options(service, state, path, ProjectImportOptions::new(force))
        .map(|outcome| outcome.asset_id)
}

pub fn import_project_asset_with_options(
    service: &ProjectImportService,
    state: &mut EditorState,
    path: &str,
    options: ProjectImportOptions,
) -> Result<ImportOutcome, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let relative_path = normalize_asset_path(path)?;
    let source_file = resolve_asset_source_file(&project_dir, &relative_path)?
        .ok_or_else(|| EditorProjectError::InvalidAssetPath(relative_path.clone()))?;

    let outcome = import_project_file(service, &source_file, options)?;
    state.set_assets(load_asset_registry(service, &project_dir)?);
    state.clear_asset_import_diagnostics_for_outcomes(std::slice::from_ref(&outcome));
    sync_store_compiled_diagnostics(service, &project_dir, state, &[]);
    state.report_info(
        format!("Imported asset {relative_path} with importer {}.", outcome.importer_id),
        "assets",
    );
    Ok(outcome)
}

/// The project-relative source file an import of `path` reads, for handing the
/// import to a worker.
pub fn project_asset_import_source(state: &EditorState, path: &str) -> Result<String, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let relative_path = normalize_asset_path(path)?;
    resolve_asset_source_file(&project_dir, &relative_path)?
        .ok_or_else(|| EditorProjectError::InvalidAssetPath(relative_path.clone()))?;
    Ok(relative_path)
}

/// The project-relative source file `asset_id` was imported from. Reads the
/// published store: a worker may hold the writer lease.
pub fn project_asset_reimport_source(state: &EditorState, asset_id: &str) -> Result<String, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let store = ProjectImportStore::open(&project_dir)?;
    let entry = store
        .registry()
        .lookup(parse_asset_id(asset_id)?)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    project_asset_import_source(state, &source_path_from_registry_path(entry.path()))
}

pub fn reimport_project_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
) -> Result<AssetId, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let write = ProjectImportStore::begin_write(&project_dir)?;
    let id = parse_asset_id(asset_id)?;
    let entry = write
        .registry()
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let source_key = entry.key().path_without_scheme().to_owned();
    let source_path = source_path_from_registry_path(entry.path());
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::InvalidAssetPath(source_path.clone()))?;
    drop(write);

    let outcome = import_project_file(service, &source_file, ProjectImportOptions::new(true))?;
    state.set_assets(load_asset_registry(service, &project_dir)?);
    state.clear_asset_import_diagnostics_for_outcomes(std::slice::from_ref(&outcome));
    let downstream = downstream_sources(&service.dependency_index()?, &source_key);
    state.clear_asset_import_diagnostics_for_paths(&downstream);
    sync_store_compiled_diagnostics(service, &project_dir, state, &[]);
    state.report_info(
        format!("Reimported asset {source_path} with importer {}.", outcome.importer_id),
        "assets",
    );
    Ok(outcome.asset_id)
}

/// What a reimport of `source` rebuilt along with it, which settles any failure
/// recorded against those sources.
fn downstream_sources(index: &BTreeMap<String, Vec<String>>, source: &str) -> Vec<String> {
    let mut downstream = BTreeSet::new();
    let mut frontier = vec![source];
    while let Some(source) = frontier.pop() {
        for owner in index.get(source).into_iter().flatten() {
            if downstream.insert(owner.clone()) {
                frontier.push(owner);
            }
        }
    }
    downstream.into_iter().collect()
}

/// Apply a completed background import to editor state — the entry point the
/// auto-import watcher (Workstream C, C1+C2) calls from the shell tick once its
/// worker has published the import generation off-thread.
///
/// Mirrors the manual-import completion tail ([`import_project_asset_with_options`]
/// / [`reimport_project_asset`]): reload the project import store, refresh the editor's
/// in-memory asset list, and log to the console. A manual, user-invoked import
/// ends the undo history; this one keeps every step it leaves valid. It
/// published a new import generation, so the recorded asset file operations
/// that replay from `asset_replays_from` are stranded unless that is still the
/// project's generation.
///
/// The store reload happens here on the main thread with a fast scan of
/// current HEAD. A queued worker completion can arrive after a newer edit or
/// undo, so its published generation must not replace the current asset rows.
/// Replay validity and rows are read from the same store snapshot.
pub fn apply_background_import_outcome(
    service: &ProjectImportService,
    state: &mut EditorState,
    outcomes: &[ImportOutcome],
    generation_sha256: &Sha256Digest,
    asset_replays_from: Option<&Sha256Digest>,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let store = ProjectImportStore::open(&project_dir)?;
    if store.generation_sha256() != Some(generation_sha256) {
        // Superseded completions still have to name a published generation.
        ProjectImportStore::open_generation(&project_dir, generation_sha256)?;
    }
    let assets = asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast)?;
    state.set_refreshed_assets(
        assets,
        super::asset_replays_stranded(store.generation_sha256(), asset_replays_from),
    );
    state.clear_asset_import_diagnostics_for_outcomes(outcomes);
    if let Some(manifest) = store.manifest(service.target()) {
        state.sync_compiled_asset_diagnostics(manifest, &[]);
    }
    match outcomes {
        [] => {}
        [outcome] => state.report_info(
            format!(
                "Reimported asset {} with importer {} in the background.",
                outcome.source_path, outcome.importer_id
            ),
            "assets",
        ),
        many => state.report_info(format!("Reimported {} assets in the background.", many.len()), "assets"),
    }
    Ok(())
}

pub fn reimport_stale_project_assets(
    service: &ProjectImportService,
    state: &mut EditorState,
) -> Result<Vec<AssetId>, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let assets = load_asset_registry_with_scan(service, &project_dir, AssetLifecycleScan::Full)?;
    let stale_source_paths = stale_source_paths_from_assets(&assets);
    state.set_assets(assets);
    refresh_data_asset_type_names(state, &project_dir);
    let imported = import_project_asset_sources(service, state, stale_source_paths)?;

    if imported.is_empty() {
        state.report_info("No stale assets to reimport.", "assets");
    } else {
        state.report_info(format!("Reimported {} stale assets.", imported.len()), "assets");
    }
    Ok(imported)
}

pub(super) fn import_project_asset_sources(
    service: &ProjectImportService,
    state: &mut EditorState,
    source_paths: Vec<String>,
) -> Result<Vec<AssetId>, EditorProjectError> {
    if source_paths.is_empty() {
        return Ok(Vec::new());
    }
    let project_dir = open_project_dir_from_state(state)?;
    let selected = source_paths
        .into_iter()
        .map(|source_path| {
            let source_path = normalize_asset_path(&source_path)?;
            let relative_path = source_path
                .strip_prefix("assets/")
                .ok_or_else(|| EditorProjectError::InvalidAssetPath(source_path.clone()))?
                .to_string();
            let source_file = resolve_asset_source_file(&project_dir, &source_path)?
                .ok_or_else(|| EditorProjectError::InvalidAssetPath(source_path.clone()))?;
            Ok::<_, EditorProjectError>((relative_path, source_file))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let source_files = selected
        .iter()
        .map(|(_, source_file)| source_file.clone())
        .collect::<Vec<_>>();
    let cancellation = ImportBatchCancellation::new();
    let completion =
        service.import_files_with_progress(&source_files, ImportOptions { force: true }, &cancellation, |_| {})?;
    let (generation_sha256, outcomes, compiled_diagnostics) = match completion {
        ImportBatchCompletion::Published {
            generation_sha256,
            outcomes,
            compiled_diagnostics,
        } => (generation_sha256, outcomes, compiled_diagnostics),
        ImportBatchCompletion::Cancelled => {
            unreachable!("a fresh selected import cancellation token cannot be cancelled")
        }
    };
    let store = ProjectImportStore::open_generation(&project_dir, &generation_sha256)?;
    state.set_assets(asset_entries_from_store(
        service,
        &project_dir,
        &store,
        AssetLifecycleScan::Fast,
    )?);
    state.clear_asset_import_diagnostics_for_outcomes(&outcomes);
    let selected_source_paths = selected
        .iter()
        .map(|(selected_path, _)| format!("assets/{selected_path}"))
        .collect::<Vec<_>>();
    state.clear_asset_import_diagnostics_for_paths(&selected_source_paths);
    if let Some(manifest) = store.manifest(service.target()) {
        state.sync_compiled_asset_diagnostics(manifest, &compiled_diagnostics);
    }
    refresh_data_asset_type_names(state, &project_dir);
    let imported = selected
        .iter()
        .filter_map(|(selected_path, _)| published_selected_asset_id(&store, service.target(), selected_path))
        .collect();
    Ok(imported)
}

fn sync_store_compiled_diagnostics(
    service: &ProjectImportService,
    project_dir: &std::path::Path,
    state: &mut EditorState,
    emitted: &[acacia_import::CompiledAssetDiagnostic],
) {
    if let Ok(store) = ProjectImportStore::open(project_dir)
        && let Some(manifest) = store.manifest(service.target())
    {
        state.sync_compiled_asset_diagnostics(manifest, emitted);
    }
}

fn published_selected_asset_id(
    store: &ProjectImportStore,
    target: &ImportTarget,
    selected_path: &str,
) -> Option<AssetId> {
    let registry_path = format!("assets/{selected_path}");
    if let Some(entry) = store.registry().lookup_by_path(&registry_path) {
        return Some(entry.id());
    }
    let selected_key = AssetKey::project(registry_path).ok()?;
    store
        .manifest(target)?
        .all_records()
        .find(|record| {
            record
                .action
                .source_inputs()
                .iter()
                .any(|input| input.is_claimed() && input.source_key() == &selected_key)
        })
        .map(|record| record.action.primary().asset_id())
}

pub(crate) fn preserve_independent_imports(
    service: &ProjectImportService,
    state: &mut EditorState,
    before: &Sha256Digest,
    generations: &BTreeSet<Sha256Digest>,
    protected_sources: &BTreeSet<AssetKey>,
) -> Result<Option<BTreeMap<Sha256Digest, Sha256Digest>>, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let store = ProjectImportStore::open(&project_dir)?;
    let Some(current) = store.generation_sha256() else {
        return Ok(None);
    };
    if current == before {
        return Ok(None);
    }
    let assets = asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast)?;
    if !state.can_preserve_imported_assets(&assets) {
        return Ok(None);
    }
    let rebased =
        ProjectImportStore::rebase_independent_history(&project_dir, before, current, generations, protected_sources)?;
    if rebased.is_some() {
        state.preserve_imported_assets(&assets);
    }
    Ok(rebased)
}
