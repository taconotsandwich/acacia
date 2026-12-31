use std::collections::{BTreeMap, BTreeSet};

use acacia_asset::{AssetKey, ImportTarget, ProjectImportStore, Sha256Digest};
use acacia_core::AssetId;
use acacia_import::{
    ImportBatchCancellation, ImportBatchCompletion, ImportOptions, ImportOutcome, ProjectImportService,
};

use crate::state::{AssetEntry, EditorState};

use super::asset_lifecycle::{
    AssetLifecycleScan, asset_entries_after_edit, asset_entries_from_store, begin_journaled_asset_write,
    committed_generation, import_project_file, load_asset_registry_with_scan, reconcile_project_store,
    refresh_data_asset_type_names, stale_source_paths_from_assets,
};
use super::paths::{
    editor_asset_trash_file, normalize_asset_path, open_project_dir_from_state, parse_asset_id,
    resolve_asset_source_file, source_path_from_registry_path,
};
use super::{AssetFileMove, AssetFilesystemOperation, EditorProjectError};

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
    show_imported_asset(service, state, &project_dir, &relative_path, &outcome)?;
    Ok(outcome)
}

/// Fold the import `outcome` of `relative_path`, which the project's store
/// holds, into `state`, with the project's other new sources. When those
/// can't be registered, the Console says why.
pub(super) fn show_imported_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    project_dir: &std::path::Path,
    relative_path: &str,
    outcome: &ImportOutcome,
) -> Result<(), EditorProjectError> {
    let store = register_new_sources(service, state, project_dir)?;
    let assets = asset_entries_after_edit(service, state, project_dir, &store);
    state.set_assets(assets);
    state.clear_asset_import_diagnostics_for_outcomes(std::slice::from_ref(outcome));
    sync_store_compiled_diagnostics(service, project_dir, state, &[]);
    state.report_info(
        format!("Imported asset {relative_path} with importer {}.", outcome.importer_id),
        "assets",
    );
    Ok(())
}

/// Register the source files of the project at `project_dir` that its store
/// does not hold yet, and answer the store. When they can't be registered,
/// the Console says why and the store stays as it was.
pub(super) fn register_new_sources(
    service: &ProjectImportService,
    state: &mut EditorState,
    project_dir: &std::path::Path,
) -> Result<ProjectImportStore, EditorProjectError> {
    match reconcile_project_store(service, project_dir) {
        Ok(store) => Ok(store),
        Err(error) => {
            state.report_error(format!("Could not register the project's new files: {error}"), "assets");
            Ok(ProjectImportStore::open(project_dir)?)
        }
    }
}

/// The project-relative source file an import of `path` reads, which for a
/// subasset's path is the file it comes from.
pub fn project_asset_import_source(state: &EditorState, path: &str) -> Result<String, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let relative_path = normalize_asset_path(&source_path_from_registry_path(path))?;
    resolve_asset_source_file(&project_dir, &relative_path)?
        .ok_or_else(|| EditorProjectError::InvalidAssetPath(relative_path.clone()))?;
    Ok(relative_path)
}

/// The asset each of `source_paths` was imported to, in their order. Reads the
/// published store: a worker may hold the writer lease.
pub fn imported_project_asset_ids(
    service: &ProjectImportService,
    state: &EditorState,
    source_paths: &[String],
) -> Result<Vec<AssetId>, EditorProjectError> {
    let store = ProjectImportStore::open(&open_project_dir_from_state(state)?)?;
    published_asset_ids(&store, service.target(), source_paths)
}

/// Import the source of `asset_id` again, from scratch, as one undo step:
/// undo puts back the import generation it replaced, with the settings and
/// imported data the asset had, and redo the new one. The operation has no
/// effect, and is no step, when the import comes out as it was.
pub fn reimport_project_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
) -> Result<(AssetFilesystemOperation, AssetId), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let (write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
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
    let store = ProjectImportStore::open(&project_dir)?;
    let after_generation_sha256 = committed_generation(&store)?;
    let label = format!("Reimport {source_path}");
    let assets = asset_entries_after_edit(service, state, &project_dir, &store);
    let mut operation = AssetFilesystemOperation::unchanged(label, project_dir.clone(), before_generation_sha256);
    operation.after_generation_sha256 = after_generation_sha256;
    record_imported_rows(state, &mut operation, assets);
    state.clear_asset_import_diagnostics_for_outcomes(std::slice::from_ref(&outcome));
    let downstream = downstream_sources(&service.dependency_index()?, &source_key);
    state.clear_asset_import_diagnostics_for_paths(&downstream);
    sync_store_compiled_diagnostics(service, &project_dir, state, &[]);
    state.report_info(
        format!("Reimported asset {source_path} with importer {}.", outcome.importer_id),
        "assets",
    );
    Ok((operation, outcome.asset_id))
}

/// Install `assets`, the rows the import `operation` left, as its undo step.
/// An import that published the generation the project was on already has no
/// effect: its rows are installed and the history stays as it is.
fn record_imported_rows(state: &mut EditorState, operation: &mut AssetFilesystemOperation, assets: Vec<AssetEntry>) {
    if operation.has_effect() {
        operation.transaction_id = state.record_asset_filesystem_edit(operation.label.clone(), assets);
    } else {
        state.set_refreshed_assets(assets, false);
    }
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
/// is an undo step of its own; this one keeps every step it leaves valid. It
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

/// Read every source again and answer with those whose assets are out of date.
pub(crate) fn stale_project_asset_sources(
    service: &ProjectImportService,
    state: &mut EditorState,
) -> Result<Vec<String>, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let assets = load_asset_registry_with_scan(service, &project_dir, AssetLifecycleScan::Full)?;
    let stale_source_paths = stale_source_paths_from_assets(&assets);
    state.set_assets(assets);
    refresh_data_asset_type_names(state, &project_dir);
    if stale_source_paths.is_empty() {
        state.report_info("No stale assets to reimport.", "assets");
    }
    Ok(stale_source_paths)
}

/// Import every stale source again, as one undo step when there is one.
pub fn reimport_stale_project_assets(
    service: &ProjectImportService,
    state: &mut EditorState,
) -> Result<(Option<AssetFilesystemOperation>, Vec<AssetId>), EditorProjectError> {
    let stale_source_paths = stale_project_asset_sources(service, state)?;
    let (operation, imported) = import_project_asset_sources(service, state, &stale_source_paths, true)?;
    if !imported.is_empty() {
        state.report_info(format!("Reimported {} stale assets.", imported.len()), "assets");
    }
    Ok((operation, imported))
}

/// Import `source_paths` in one batch, from scratch when `force` holds, as
/// one undo step, and answer with that step and the asset each was imported
/// to, in their order; no step when there is nothing to import, and one
/// without effect when every import comes out as it was. A source that
/// fails leaves every asset as it was. Undo puts back the import generation
/// the batch replaced and moves each source it registered for the first
/// time into the editor trash; redo brings both back.
pub(crate) fn import_project_asset_sources(
    service: &ProjectImportService,
    state: &mut EditorState,
    source_paths: &[String],
    force: bool,
) -> Result<(Option<AssetFilesystemOperation>, Vec<AssetId>), EditorProjectError> {
    if source_paths.is_empty() {
        return Ok((None, Vec::new()));
    }
    let project_dir = open_project_dir_from_state(state)?;
    let source_paths = source_paths
        .iter()
        .map(|path| project_asset_import_source(state, path))
        .collect::<Result<Vec<_>, _>>()?;
    let source_files = source_paths
        .iter()
        .map(|path| project_dir.join(path))
        .collect::<Vec<_>>();
    let (write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
    let registered: BTreeSet<&String> = source_paths
        .iter()
        .filter(|path| write.registry().lookup_by_path(path).is_some())
        .collect();
    drop(write);
    let cancellation = ImportBatchCancellation::new();
    let completion =
        service.import_files_with_progress(&source_files, ImportOptions { force }, &cancellation, |_| {})?;
    let (generation_sha256, outcomes, compiled_diagnostics) = match completion {
        ImportBatchCompletion::Published {
            generation_sha256,
            outcomes,
            compiled_diagnostics,
            ..
        } => (generation_sha256, outcomes, compiled_diagnostics),
        ImportBatchCompletion::Cancelled => {
            unreachable!("a fresh selected import cancellation token cannot be cancelled")
        }
    };
    let store = ProjectImportStore::open_generation(&project_dir, &generation_sha256)?;
    let step = ImportStep {
        project_dir: &project_dir,
        source_paths: &source_paths,
        registered: &registered,
        before_generation_sha256,
        after_generation_sha256: generation_sha256,
    };
    let operation = record_import_step(service, state, &store, step, &outcomes, &compiled_diagnostics)?;
    let imported = published_asset_ids(&store, service.target(), &source_paths)?;
    Ok((Some(operation), imported))
}

/// An import of `source_paths` that moved the store from one generation
/// to the next.
struct ImportStep<'a> {
    project_dir: &'a std::path::Path,
    source_paths: &'a [String],
    /// The sources the store held before: undoing the import keeps them
    /// and trashes the rest, which it added.
    registered: &'a BTreeSet<&'a String>,
    before_generation_sha256: Sha256Digest,
    after_generation_sha256: Sha256Digest,
}

/// Fold the import `step` published into `state` from `store`, its
/// generation, and record it as one undo step when it has an effect.
fn record_import_step(
    service: &ProjectImportService,
    state: &mut EditorState,
    store: &ProjectImportStore,
    step: ImportStep<'_>,
    outcomes: &[ImportOutcome],
    compiled_diagnostics: &[acacia_import::CompiledAssetDiagnostic],
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let ImportStep {
        project_dir,
        source_paths,
        registered,
        before_generation_sha256,
        after_generation_sha256,
    } = step;
    let moves = source_paths
        .iter()
        .filter(|path| !registered.contains(path))
        .filter_map(|path| {
            let entry = store.registry().lookup_by_path(path)?;
            Some(AssetFileMove {
                from: editor_asset_trash_file(project_dir, entry),
                to: project_dir.join(path),
            })
        })
        .collect();
    let label = match source_paths {
        [path] => format!("Import {path}"),
        many => format!("Import {} assets", many.len()),
    };
    let assets = asset_entries_after_edit(service, state, project_dir, store);
    let mut operation = AssetFilesystemOperation::unchanged(label, project_dir.to_path_buf(), before_generation_sha256);
    operation.after_generation_sha256 = after_generation_sha256;
    operation.moves = moves;
    record_imported_rows(state, &mut operation, assets);
    state.clear_asset_import_diagnostics_for_outcomes(outcomes);
    state.clear_asset_import_diagnostics_for_paths(source_paths);
    if let Some(manifest) = store.manifest(service.target()) {
        state.sync_compiled_asset_diagnostics(manifest, compiled_diagnostics);
    }
    refresh_data_asset_type_names(state, project_dir);
    Ok(operation)
}

/// Fold a background import of `source_paths` someone asked for, which
/// published `after`, into `state` as one undo step. The step can replay
/// only when the import began on `before`, the asset history replays from
/// there or holds no file step, and the store's head is still `after`;
/// otherwise this changes nothing and answers `None`.
pub(crate) fn journal_background_import(
    service: &ProjectImportService,
    state: &mut EditorState,
    source_paths: &[String],
    outcomes: &[ImportOutcome],
    after: &Sha256Digest,
    before: Option<&Sha256Digest>,
    asset_replays_from: Option<&Sha256Digest>,
) -> Result<Option<AssetFilesystemOperation>, EditorProjectError> {
    let Some(before) = before.filter(|before| asset_replays_from.is_none_or(|replays_from| replays_from == *before))
    else {
        return Ok(None);
    };
    let project_dir = open_project_dir_from_state(state)?;
    let store = ProjectImportStore::open(&project_dir)?;
    if store.generation_sha256() != Some(after) {
        return Ok(None);
    }
    let base = ProjectImportStore::open_generation(&project_dir, before)?;
    let registered: BTreeSet<&String> = source_paths
        .iter()
        .filter(|path| base.registry().lookup_by_path(path).is_some())
        .collect();
    drop(base);
    let step = ImportStep {
        project_dir: &project_dir,
        source_paths,
        registered: &registered,
        before_generation_sha256: before.clone(),
        after_generation_sha256: after.clone(),
    };
    record_import_step(service, state, &store, step, outcomes, &[]).map(Some)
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

fn published_asset_ids(
    store: &ProjectImportStore,
    target: &ImportTarget,
    source_paths: &[String],
) -> Result<Vec<AssetId>, EditorProjectError> {
    source_paths
        .iter()
        .map(|path| {
            published_asset_id(store, target, path).ok_or_else(|| EditorProjectError::AssetNotFound(path.clone()))
        })
        .collect()
}

/// The asset at `source_path`, or the asset whose import claims that file.
fn published_asset_id(store: &ProjectImportStore, target: &ImportTarget, source_path: &str) -> Option<AssetId> {
    if let Some(entry) = store.registry().lookup_by_path(source_path) {
        return Some(entry.id());
    }
    let source_key = AssetKey::project(source_path).ok()?;
    store
        .manifest(target)?
        .all_records()
        .find(|record| {
            record
                .action
                .source_inputs()
                .iter()
                .any(|input| input.is_claimed() && input.source_key() == &source_key)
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
