use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use acacia_asset::{
    ImportManifest, ImporterCatalog, ProjectImportStore, ProjectImportWrite,
    registry::{AssetRegistry, RegistryEntry},
};
use acacia_fs::{SymlinkPolicy, WalkOptions, walk_files_ignoring};
use acacia_import::{ImportFailure, ImportOptions, ImportOutcome, ProjectImportService, ProjectImportTransaction};
use acacia_project::ignore::ProjectIgnore;

use crate::data_fields::DataAssetManifest;
use crate::state::{AssetEntry, AssetLifecycleState, EditorState};

use super::EditorProjectError;
use super::asset_import::ProjectImportOptions;
use super::paths::{normalize_asset_path, source_path_from_registry_path};
use acacia_paths::editor_scripts_native_dir;

#[path = "asset_lifecycle/entries.rs"]
mod entries;
#[path = "asset_lifecycle/lifecycle_state.rs"]
mod lifecycle_state;
#[path = "asset_lifecycle/registry_io.rs"]
mod registry_io;
use lifecycle_state::AssetLifecycleScanContext;
#[cfg(any(test, feature = "import-worker-fixtures"))]
pub use registry_io::fixture_worker_executable;
#[cfg(test)]
pub(crate) use registry_io::project_import_service_for_project_target;
pub(crate) use registry_io::{
    begin_journaled_asset_write, commit_project_asset_write, committed_generation, project_import_service_for_project,
    register_project_source_asset, validate_asset_registry_for_project,
};
pub fn load_asset_registry(
    service: &ProjectImportService,
    project_dir: &Path,
) -> Result<Vec<AssetEntry>, EditorProjectError> {
    load_asset_registry_with_scan(service, project_dir, AssetLifecycleScan::Fast)
}

pub(crate) struct PreparedAssetRegistryRefresh {
    assets: Vec<AssetEntry>,
    write: ProjectImportWrite,
    changed: bool,
}

pub(crate) struct AssetRegistryRefreshFailure {
    message: String,
    lease: Box<acacia_asset::ProjectImportCommitLease>,
}

impl AssetRegistryRefreshFailure {
    pub(crate) fn into_message_and_lease(self) -> (String, acacia_asset::ProjectImportCommitLease) {
        (self.message, *self.lease)
    }
}

impl PreparedAssetRegistryRefresh {
    pub(crate) fn base_generation_sha256(&self) -> Option<&acacia_asset::Sha256Digest> {
        self.write.base_generation_sha256()
    }

    /// The staged registry, for a caller that has to judge it before it commits.
    pub(crate) fn registry(&self) -> &AssetRegistry {
        self.write.registry()
    }

    pub(crate) fn expected_generation_sha256(&self) -> Result<Option<acacia_asset::Sha256Digest>, EditorProjectError> {
        if self.changed {
            self.write
                .candidate_generation_sha256()
                .map(Some)
                .map_err(EditorProjectError::from)
        } else {
            Ok(self.write.base_generation_sha256().cloned())
        }
    }

    pub(crate) fn commit(self, service: &ProjectImportService) -> Result<Vec<AssetEntry>, EditorProjectError> {
        let Self { assets, write, changed } = self;
        let store = if changed {
            commit_project_asset_write(service, write)?
        } else if let Some(base_generation_sha256) = write.base_generation_sha256().cloned() {
            let store = write.open_generation(&base_generation_sha256)?;
            drop(write);
            store
        } else {
            write.commit()?
        };
        drop(store);
        Ok(assets)
    }

    pub(crate) fn commit_retaining_lease(
        self,
        service: &ProjectImportService,
    ) -> Result<
        (
            Vec<AssetEntry>,
            Option<acacia_asset::Sha256Digest>,
            acacia_asset::ProjectImportCommitLease,
        ),
        AssetRegistryRefreshFailure,
    > {
        let Self { assets, write, changed } = self;
        if changed && let Err(error) = validate_asset_registry_for_project(service, write.registry()) {
            return Err(AssetRegistryRefreshFailure {
                message: error.to_string(),
                lease: Box::new(write.into_commit_lease()),
            });
        }
        let (store, lease) = if changed || write.base_generation_sha256().is_none() {
            match write.commit_retaining_lease() {
                Ok(committed) => committed,
                Err(failure) => {
                    let (error, lease) = failure.into_error_and_lease();
                    return Err(AssetRegistryRefreshFailure {
                        message: error.to_string(),
                        lease: Box::new(lease),
                    });
                }
            }
        } else {
            let base_generation_sha256 = write
                .base_generation_sha256()
                .expect("unchanged prepared refresh has a captured base generation")
                .clone();
            let store = match write.open_generation(&base_generation_sha256) {
                Ok(store) => store,
                Err(error) => {
                    return Err(AssetRegistryRefreshFailure {
                        message: error.to_string(),
                        lease: Box::new(write.into_commit_lease()),
                    });
                }
            };
            (store, write.into_commit_lease())
        };
        Ok((assets, store.generation_sha256().cloned(), lease))
    }
}

pub(crate) fn prepare_asset_registry_refresh(
    service: &ProjectImportService,
    project_dir: &Path,
) -> Result<PreparedAssetRegistryRefresh, EditorProjectError> {
    let write = ProjectImportStore::begin_write(project_dir)?;
    prepare_asset_registry_refresh_with_write(service, project_dir, write)
}

pub(crate) fn prepare_asset_registry_refresh_with_write(
    service: &ProjectImportService,
    project_dir: &Path,
    mut write: ProjectImportWrite,
) -> Result<PreparedAssetRegistryRefresh, EditorProjectError> {
    let ignore = ProjectIgnore::load(project_dir)?;
    let changed = reconcile_source_assets(project_dir, write.registry_mut(), service, &ignore)?;
    let assets = asset_entries_from_write(service, project_dir, &write, &ignore)?;
    Ok(PreparedAssetRegistryRefresh { assets, write, changed })
}

pub(crate) fn load_asset_registry_with_scan(
    service: &ProjectImportService,
    project_dir: &Path,
    scan: AssetLifecycleScan,
) -> Result<Vec<AssetEntry>, EditorProjectError> {
    if scan == AssetLifecycleScan::Fast {
        return prepare_asset_registry_refresh(service, project_dir)?.commit(service);
    }
    let ignore = ProjectIgnore::load(project_dir)?;
    let store = reconcile_project_store_with_ignore(service, project_dir, &ignore)?;
    asset_entries_from_store_with_ignore(service, project_dir, &store, scan, &ignore, refuse_unreadable)
}

/// Register the project's new sources, as [`reconcile_source_assets`] finds
/// them, and answer the store that holds them.
pub(super) fn reconcile_project_store(
    service: &ProjectImportService,
    project_dir: &Path,
) -> Result<ProjectImportStore, EditorProjectError> {
    let ignore = ProjectIgnore::load(project_dir)?;
    reconcile_project_store_with_ignore(service, project_dir, &ignore)
}

fn reconcile_project_store_with_ignore(
    service: &ProjectImportService,
    project_dir: &Path,
    ignore: &ProjectIgnore,
) -> Result<ProjectImportStore, EditorProjectError> {
    let mut write = ProjectImportStore::begin_write(project_dir)?;
    if reconcile_source_assets(project_dir, write.registry_mut(), service, ignore)? {
        return commit_project_asset_write(service, write);
    }
    match write.base_generation_sha256() {
        Some(generation) => Ok(write.open_generation(generation)?),
        None => {
            drop(write);
            Ok(ProjectImportStore::open(project_dir)?)
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AssetLifecycleScan {
    Fast,
    Full,
}

pub(crate) fn stale_source_paths_from_assets(assets: &[AssetEntry]) -> Vec<String> {
    let mut stale_source_paths = assets
        .iter()
        .filter(|asset| asset.lifecycle_state == AssetLifecycleState::ImportStale)
        .map(|asset| source_path_from_registry_path(&asset.path))
        .collect::<Vec<_>>();
    stale_source_paths.sort();
    stale_source_paths.dedup();
    stale_source_paths
}

/// Authored file types that are visible in the asset registry but do not have
/// an importer. Importable formats are discovered exclusively through the
/// project service's package-filtered catalog.
const DIRECT_AUTHORED_ASSET_EXTENSIONS: &[&str] = &["cs"];

/// Reconcile the registry with the project's `assets/` tree: register any
/// source asset files that exist on disk but are absent from the registry, and
/// stamp canonical metadata for the directly-authored types the editor owns.
/// Importer-owned entries keep the type last written by their importer.
/// This mirrors Unity's `AssetDatabase.Refresh` so files created outside the
/// editor become visible and attachable. Returns whether the registry changed.
fn reconcile_source_assets(
    project_dir: &Path,
    registry: &mut AssetRegistry,
    service: &ProjectImportService,
    ignore: &ProjectIgnore,
) -> Result<bool, EditorProjectError> {
    service.validate_registry(registry)?;
    let project_dir = project_dir.canonicalize()?;
    let project_dir = project_dir.as_path();
    let assets_dir = project_dir.join("assets");
    if !assets_dir.is_dir() {
        return Ok(false);
    }
    let mut changed = false;
    // The files come back sorted by path, so newly-discovered source assets
    // are registered in a deterministic order instead of whatever order the
    // filesystem hands back - the registration order here is what every
    // downstream asset listing (editor UI, `GetAssets`, `Search`,
    // `Session.Snapshot`) ultimately reflects.
    let discovered = collect_source_asset_files(ignore, &assets_dir, service)?;
    for absolute in discovered {
        let Ok(relative) = absolute.strip_prefix(project_dir) else {
            continue;
        };
        let relative = relative.to_string_lossy().replace('\\', "/");
        let Ok(relative) = normalize_asset_path(&relative) else {
            continue;
        };
        let current_type = registry
            .lookup_by_path(&relative)
            .map(|entry| entry.type_name().to_owned());
        let editor_owns_type = is_direct_authored_asset(&absolute);
        if editor_owns_type {
            let type_name = canonical_source_asset_type(&absolute, &relative)?;
            if current_type.as_deref() == Some(type_name.as_str()) {
                continue;
            }
            registry.register_authored_source(&relative, &type_name)?;
            changed = true;
        } else if current_type.is_none() {
            let type_name = canonical_source_asset_type(&absolute, &relative)?;
            service.register_imported_source(registry, &relative, type_name)?;
            changed = true;
        }
    }
    service.validate_registry(registry)?;
    Ok(changed)
}

/// The type a source is registered under: the one a data asset's header
/// names, else the one its extension means.
pub(super) fn canonical_source_asset_type(
    absolute_path: &Path,
    registry_path: &str,
) -> Result<String, EditorProjectError> {
    let extension = Path::new(registry_path)
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("acaciadata") => acacia_asset::read_acaciadata_type_header(absolute_path)
            .map_err(|_| EditorProjectError::InvalidDataAssetTypeHeader(registry_path.to_owned())),
        Some("acacia") => Ok("acacia.node.nodeasset".to_string()),
        Some(extension) => Ok(acacia_asset::asset_type_for_path(extension).to_string()),
        None => Ok(acacia_asset::asset_type_for_path(registry_path).to_string()),
    }
}

/// The source files below `assets_dir` the registry tracks, sorted by path:
/// direct-authored files and the files an importer claims.
///
/// The walk prunes hidden directories, C# build output (`obj`, `bin`) and
/// every native script crate directory the importer catalog names, so none of
/// them is ever read. As for import discovery, a script crate's sources, the
/// fixtures it embeds and its build's `target/` belong to the crate, whatever
/// their file type. Symbolic links are skipped.
fn collect_source_asset_files(
    ignore: &ProjectIgnore,
    assets_dir: &Path,
    service: &ProjectImportService,
) -> Result<Vec<PathBuf>, EditorProjectError> {
    let script_crates = script_crate_dirs(service)?;
    let files = walk_files_ignoring(
        assets_dir,
        WalkOptions::default().skip_hidden().symlinks(SymlinkPolicy::Skip),
        ignore.rules().clone(),
        move |below| is_script_crate_dir(&script_crates, below) || is_build_output_dir(below),
    )?;
    let mut sources = Vec::new();
    for path in files {
        if is_direct_authored_asset(&path) || service.has_importer_for_file(&path)? {
            sources.push(path);
        }
    }
    Ok(sources)
}

/// The native script crate directories the importer catalog names, relative
/// to the project's assets folder.
fn script_crate_dirs(service: &ProjectImportService) -> Result<Vec<PathBuf>, EditorProjectError> {
    Ok(service
        .catalog_snapshot()?
        .script_crates()
        .iter()
        .filter_map(|key| key.path_without_scheme().strip_prefix("assets/"))
        .map(PathBuf::from)
        .collect())
}

fn is_script_crate_dir(script_crates: &[PathBuf], below_assets: &Path) -> bool {
    script_crates.iter().any(|crate_dir| crate_dir == below_assets)
}

/// Whether the project path `relative_path` lies inside a native script crate,
/// under the crate list and rule the asset scan prunes by.
fn in_script_crate(service: &ProjectImportService, relative_path: &str) -> Result<bool, EditorProjectError> {
    let Ok(below_assets) = Path::new(relative_path).strip_prefix("assets") else {
        return Ok(false);
    };
    let script_crates = script_crate_dirs(service)?;
    Ok(below_assets
        .ancestors()
        .any(|dir| is_script_crate_dir(&script_crates, dir)))
}

fn is_direct_authored_asset(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .is_some_and(|extension| DIRECT_AUTHORED_ASSET_EXTENSIONS.contains(&extension.as_str()))
}

fn is_build_output_dir(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("obj") || name.eq_ignore_ascii_case("bin"))
}

pub(crate) fn import_project_file(
    service: &ProjectImportService,
    source_file: &Path,
    options: ProjectImportOptions,
) -> Result<ImportOutcome, ImportFailure> {
    let mut transaction = service.begin()?;
    let outcome = transaction.import_file_with_options(source_file, ImportOptions { force: options.force })?;
    transaction.commit()?;
    Ok(outcome)
}

/// The lowercased file extensions that have a registered importer for this
/// project's enabled engine packages. The editor shell's auto-import watcher
/// queries this once so it fires only for files an importer can actually handle
/// (models, textures, audio, ...), rather than hardcoding a list that would
/// drift from the importer registry.
pub fn project_importable_extensions(service: &ProjectImportService) -> Result<Vec<String>, EditorProjectError> {
    let mut extensions: Vec<String> = service
        .catalog_snapshot()?
        .importers()
        .iter()
        .flat_map(|entry| entry.metadata().extensions.iter().cloned())
        .map(|extension| extension.to_lowercase())
        .collect();
    extensions.sort();
    extensions.dedup();
    Ok(extensions)
}

pub fn project_import_dependency_index(
    service: &ProjectImportService,
) -> Result<BTreeMap<String, Vec<String>>, EditorProjectError> {
    Ok(service.dependency_index()?)
}

pub(crate) fn asset_entries_from_store(
    service: &ProjectImportService,
    project_dir: &Path,
    store: &ProjectImportStore,
    scan: AssetLifecycleScan,
) -> Result<Vec<AssetEntry>, EditorProjectError> {
    asset_entries_from_store_with(service, project_dir, store, scan, refuse_unreadable)
}

/// The asset rows after an edit that `store` already holds, which stands and
/// has to stay undoable whether or not every asset can be read. An asset
/// that can't keeps the row `state` shows, and the Console names it; the
/// next refresh reads it again.
pub(crate) fn asset_entries_after_edit(
    service: &ProjectImportService,
    state: &mut EditorState,
    project_dir: &Path,
    store: &ProjectImportStore,
) -> Vec<AssetEntry> {
    let mut failures = Vec::new();
    let shown = state.assets();
    let listed =
        asset_entries_from_store_with(service, project_dir, store, AssetLifecycleScan::Fast, |entry, error| {
            failures.push(format!("{} ({error})", entry.path()));
            let id = entry.id().to_string();
            Ok(shown.iter().find(|asset| asset.id == id).cloned())
        });
    let assets = listed.unwrap_or_else(|error| {
        failures = vec![error.to_string()];
        shown.to_vec()
    });
    if !failures.is_empty() {
        state.report_error(
            format!(
                "The asset list still shows what it last read of assets that can't be read now: {}",
                failures.join("; ")
            ),
            "assets",
        );
    }
    assets
}

/// What a listing shows of an asset that can't be read: the row to show, or
/// none, or the error that ends the listing.
type Unreadable = Result<Option<AssetEntry>, EditorProjectError>;

fn refuse_unreadable(_: &RegistryEntry, error: EditorProjectError) -> Unreadable {
    Err(error)
}

fn asset_entries_from_store_with(
    service: &ProjectImportService,
    project_dir: &Path,
    store: &ProjectImportStore,
    scan: AssetLifecycleScan,
    unreadable: impl FnMut(&RegistryEntry, EditorProjectError) -> Unreadable,
) -> Result<Vec<AssetEntry>, EditorProjectError> {
    let ignore = ProjectIgnore::load(project_dir)?;
    asset_entries_from_store_with_ignore(service, project_dir, store, scan, &ignore, unreadable)
}

fn asset_entries_from_store_with_ignore(
    service: &ProjectImportService,
    project_dir: &Path,
    store: &ProjectImportStore,
    scan: AssetLifecycleScan,
    ignore: &ProjectIgnore,
    unreadable: impl FnMut(&RegistryEntry, EditorProjectError) -> Unreadable,
) -> Result<Vec<AssetEntry>, EditorProjectError> {
    let catalog = service.catalog_snapshot()?;
    service.validate_registry(store.registry())?;
    let empty_manifest = ImportManifest::new(service.target().clone());
    let import_manifest = store.manifest(service.target()).unwrap_or(&empty_manifest);
    let stale_assets = match scan {
        AssetLifecycleScan::Fast => None,
        AssetLifecycleScan::Full => Some(service.stale_assets()?.into_iter().collect()),
    };
    match scan {
        AssetLifecycleScan::Fast => asset_entries_from_registry_with_context(
            project_dir,
            store.registry(),
            import_manifest,
            &catalog,
            ignore,
            AssetLifecycleScanContext::Fast,
            unreadable,
        ),
        AssetLifecycleScan::Full => asset_entries_from_registry_with_context(
            project_dir,
            store.registry(),
            import_manifest,
            &catalog,
            ignore,
            AssetLifecycleScanContext::Full(
                stale_assets
                    .as_ref()
                    .expect("full lifecycle scan resolves stale assets"),
            ),
            unreadable,
        ),
    }
}

fn asset_entries_from_write(
    service: &ProjectImportService,
    project_dir: &Path,
    write: &ProjectImportWrite,
    ignore: &ProjectIgnore,
) -> Result<Vec<AssetEntry>, EditorProjectError> {
    let catalog = service.catalog_snapshot()?;
    service.validate_registry(write.registry())?;
    let empty_manifest = ImportManifest::new(service.target().clone());
    let import_manifest = write.manifest(service.target()).unwrap_or(&empty_manifest);
    asset_entries_from_registry_with_context(
        project_dir,
        write.registry(),
        import_manifest,
        &catalog,
        ignore,
        AssetLifecycleScanContext::Fast,
        refuse_unreadable,
    )
}

pub(crate) fn asset_entries_from_import_transaction(
    service: &ProjectImportService,
    project_dir: &Path,
    transaction: &ProjectImportTransaction<'_>,
) -> Result<Vec<AssetEntry>, EditorProjectError> {
    let ignore = ProjectIgnore::load(project_dir)?;
    let catalog = service.catalog_snapshot()?;
    service.validate_registry(transaction.registry())?;
    asset_entries_from_registry_with_context(
        project_dir,
        transaction.registry(),
        transaction.manifest(),
        &catalog,
        &ignore,
        AssetLifecycleScanContext::Fast,
        refuse_unreadable,
    )
}

fn asset_entries_from_registry_with_context(
    project_dir: &Path,
    registry: &AssetRegistry,
    import_manifest: &ImportManifest,
    catalog: &ImporterCatalog,
    ignore: &ProjectIgnore,
    scan: AssetLifecycleScanContext<'_>,
    mut unreadable: impl FnMut(&RegistryEntry, EditorProjectError) -> Unreadable,
) -> Result<Vec<AssetEntry>, EditorProjectError> {
    // The harvested data-asset schema is read once per registry rebuild and
    // reused for every entry.
    let data_manifest = load_data_asset_manifest(project_dir);
    registry
        .all_entries()
        .iter()
        .filter(|entry| ignore.ignored_registry_entry_path(entry).is_none())
        .filter_map(|entry| {
            entries::from_registry_entry(
                project_dir,
                registry,
                catalog,
                entry,
                import_manifest,
                &data_manifest,
                scan,
            )
            .map(Some)
            .or_else(|error| unreadable(entry, error))
            .transpose()
        })
        .collect()
}

/// Load the harvested data-asset schema from the editor's scripts-native output.
/// A missing or invalid manifest is not fatal here: the data inspector falls back
/// to a read-only hint, so a never-built project still lists its data assets.
pub(crate) fn load_data_asset_manifest(project_dir: &Path) -> DataAssetManifest {
    let scripts_native = editor_scripts_native_dir(project_dir);
    DataAssetManifest::load(&scripts_native).unwrap_or_default()
}

/// Refresh the cached data-asset type names from the project's harvested manifest
/// into `state`, so the snapshot's "New Data Asset" type list reflects the current
/// schema. Called wherever the asset registry is reloaded (project open, asset
/// refresh after a script build). A never-built project yields an empty list.
pub(crate) fn refresh_data_asset_type_names(state: &mut EditorState, project_dir: &Path) {
    state.set_data_asset_type_names(load_data_asset_manifest(project_dir).type_names());
}

pub(crate) fn asset_entry_from_registry_entry(
    service: &ProjectImportService,
    project_dir: &Path,
    store: &ProjectImportStore,
    entry: &RegistryEntry,
    data_manifest: &DataAssetManifest,
    scan: AssetLifecycleScan,
) -> Result<AssetEntry, EditorProjectError> {
    let catalog = service.catalog_snapshot()?;
    service.validate_registry(store.registry())?;
    let registry = store.registry();
    let empty_manifest = ImportManifest::new(service.target().clone());
    let import_manifest = store.manifest(service.target()).unwrap_or(&empty_manifest);
    let stale_assets = match scan {
        AssetLifecycleScan::Fast => None,
        AssetLifecycleScan::Full => Some(service.stale_assets()?.into_iter().collect()),
    };
    let scan = stale_assets
        .as_ref()
        .map_or(AssetLifecycleScanContext::Fast, |stale_assets| {
            AssetLifecycleScanContext::Full(stale_assets)
        });
    entries::from_registry_entry(
        project_dir,
        registry,
        &catalog,
        entry,
        import_manifest,
        data_manifest,
        scan,
    )
}

#[cfg(test)]
#[path = "../tests/project/asset_lifecycle/dependency_index_tests/mod.rs"]
mod dependency_index_tests;
