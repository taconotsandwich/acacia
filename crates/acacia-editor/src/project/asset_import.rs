use std::path::{Path, PathBuf};

use acacia_core::AssetId;

use crate::state::EditorState;

use super::asset_lifecycle::{
    import_project_file, load_asset_registry, load_asset_registry_with_scan,
    refresh_data_asset_type_names, stale_source_paths_from_assets, AssetLifecycleScan,
};
use super::paths::{
    normalize_asset_path, open_project_dir_from_state, parse_asset_id, resolve_asset_source_file,
    source_path_from_registry_path,
};
use super::{read_asset_registry, EditorProjectError};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectImportOptions {
    pub force: bool,
    pub importer_id: Option<String>,
}

impl ProjectImportOptions {
    pub fn new(force: bool) -> Self {
        Self {
            force,
            importer_id: None,
        }
    }

    pub fn with_importer(mut self, importer_id: impl Into<String>) -> Self {
        self.importer_id = Some(importer_id.into());
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectImportOutcome {
    pub asset_id: AssetId,
    pub importer_id: String,
    pub source_path: String,
    pub executed: bool,
    pub artifacts: Vec<ProjectArtifactChange>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectArtifactChangeKind {
    Added,
    Updated,
    Removed,
    Unchanged,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectArtifactChange {
    pub kind: ProjectArtifactChangeKind,
    pub asset_id: AssetId,
    pub subasset: Option<String>,
    pub type_name: String,
    pub output_path: PathBuf,
    pub output_hash: String,
    pub dependencies: Vec<AssetId>,
}

impl From<acacia_import::ArtifactChangeKind> for ProjectArtifactChangeKind {
    fn from(kind: acacia_import::ArtifactChangeKind) -> Self {
        match kind {
            acacia_import::ArtifactChangeKind::Added => Self::Added,
            acacia_import::ArtifactChangeKind::Updated => Self::Updated,
            acacia_import::ArtifactChangeKind::Removed => Self::Removed,
            acacia_import::ArtifactChangeKind::Unchanged => Self::Unchanged,
        }
    }
}

impl From<acacia_import::ArtifactChange> for ProjectArtifactChange {
    fn from(change: acacia_import::ArtifactChange) -> Self {
        Self {
            kind: change.kind.into(),
            asset_id: change.asset_id,
            subasset: change.subasset,
            type_name: change.type_name,
            output_path: change.output_path,
            output_hash: change.output_hash,
            dependencies: change.dependencies,
        }
    }
}

pub fn import_project_asset(
    state: &mut EditorState,
    path: &str,
    force: bool,
) -> Result<AssetId, EditorProjectError> {
    import_project_asset_with_options(state, path, ProjectImportOptions::new(force))
        .map(|outcome| outcome.asset_id)
}

pub fn import_project_asset_with_options(
    state: &mut EditorState,
    path: &str,
    options: ProjectImportOptions,
) -> Result<ProjectImportOutcome, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let relative_path = normalize_asset_path(path)?;
    let source_file = resolve_asset_source_file(&project_dir, &relative_path)?
        .ok_or_else(|| EditorProjectError::InvalidAssetPath(relative_path.clone()))?;

    let outcome = import_project_file(&project_dir, &source_file, options)?;
    state.set_assets(load_asset_registry(&project_dir)?);
    state.report_info(
        format!(
            "Imported asset {relative_path} with importer {}.",
            outcome.importer_id
        ),
        "assets",
    );
    Ok(outcome)
}

/// Run a single-file import off the UI thread, with no [`EditorState`]: the
/// entry point the editor shell's background auto-import worker calls. Writes
/// `assets.registry` + `import.manifest` exactly like the manual path
/// ([`import_project_asset_with_options`]); the shell then folds the outcome
/// back on the UI thread via [`apply_background_import_outcome`]. The caller
/// holds the import lock around this so the registry cycle serializes against
/// the session's manual imports.
pub fn import_project_file_headless(
    project_dir: &Path,
    source_file: &Path,
    options: ProjectImportOptions,
) -> Result<ProjectImportOutcome, EditorProjectError> {
    import_project_file(project_dir, source_file, options)
}

pub fn reimport_project_asset(
    state: &mut EditorState,
    asset_id: &str,
) -> Result<AssetId, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let source_path = source_path_from_registry_path(&entry.path);
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::InvalidAssetPath(source_path.clone()))?;

    let outcome = import_project_file(&project_dir, &source_file, ProjectImportOptions::new(true))?;
    state.set_assets(load_asset_registry(&project_dir)?);
    state.report_info(
        format!(
            "Reimported asset {source_path} with importer {}.",
            outcome.importer_id
        ),
        "assets",
    );
    Ok(outcome.asset_id)
}

/// Apply a completed background import to editor state — the entry point the
/// auto-import watcher (Workstream C, C1+C2) calls from the shell tick once its
/// worker has run the import(s) and rewritten `assets.registry` off-thread.
///
/// Mirrors the manual-import completion tail ([`import_project_asset_with_options`]
/// / [`reimport_project_asset`]): reload the registry, refresh the editor's
/// in-memory asset list, and log to the console — but applies the new list
/// through [`EditorState::set_assets_preserving_history`] instead of
/// [`EditorState::set_assets`], so the user's undo stack survives. Manual,
/// user-invoked imports keep clearing history (today's accepted behavior); only
/// this background path preserves it.
///
/// The registry reload happens here on the main thread with a `Fast` scan,
/// exactly like the manual path — the worker already wrote the registry, so this
/// only refreshes the editor's view of it. `outcomes` is the batch the debounced
/// worker reimported in one cycle; it is used only to phrase the console line.
pub fn apply_background_import_outcome(
    state: &mut EditorState,
    outcomes: &[ProjectImportOutcome],
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    state.set_assets_preserving_history(load_asset_registry(&project_dir)?);
    match outcomes {
        [] => {}
        [outcome] => state.report_info(
            format!(
                "Reimported asset {} with importer {} in the background.",
                outcome.source_path, outcome.importer_id
            ),
            "assets",
        ),
        many => state.report_info(
            format!("Reimported {} assets in the background.", many.len()),
            "assets",
        ),
    }
    Ok(())
}

pub fn reimport_stale_project_assets(
    state: &mut EditorState,
) -> Result<Vec<AssetId>, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let assets = load_asset_registry_with_scan(&project_dir, AssetLifecycleScan::Full)?;
    let stale_source_paths = stale_source_paths_from_assets(&assets);
    state.set_assets(assets);
    refresh_data_asset_type_names(state, &project_dir);
    let imported = import_project_asset_sources(state, stale_source_paths)?;

    if imported.is_empty() {
        state.report_info("No stale assets to reimport.", "assets");
    } else {
        state.report_info(
            format!("Reimported {} stale assets.", imported.len()),
            "assets",
        );
    }
    Ok(imported)
}

pub(super) fn import_project_asset_sources(
    state: &mut EditorState,
    source_paths: Vec<String>,
) -> Result<Vec<AssetId>, EditorProjectError> {
    let mut imported = Vec::new();
    for source_path in source_paths {
        imported.push(import_project_asset(state, &source_path, true)?);
    }
    Ok(imported)
}
