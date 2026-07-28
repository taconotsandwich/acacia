use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use acacia_asset::{
    registry::{AssetRegistry, RegistryEntry},
    ImportManifest, ImporterCatalog, ProjectImportStore, ProjectImportWrite,
};
use acacia_import::{
    ImportFailure, ImportOptions, ImportOutcome, ProjectImportService, ProjectImportTransaction,
};

use crate::data_fields::DataAssetManifest;
use crate::state::{AssetEntry, AssetLifecycleState, EditorState, InspectorField};

#[cfg(feature = "editor-package-acacia-animation")]
use super::animation::animation_clip_inspector_fields;
use super::asset_import::ProjectImportOptions;
use super::data_inspector::{data_inspector_fields, data_kind_label, data_type_name_for_entry};
use super::material_inspector::material_inspector_fields;
use super::paths::{
    asset_name, normalize_asset_path, resolve_asset_source_file, source_path_from_registry_path,
};
use super::scripts::EDITOR_SCRIPT_OUTPUT_DIR;
#[cfg(feature = "editor-package-acacia-timeline")]
use super::timeline::timeline_inspector_fields;
use super::video_inspector::video_inspector_fields;
use super::EditorProjectError;

#[path = "asset_lifecycle/registry_io.rs"]
mod registry_io;
#[cfg(test)]
use registry_io::fixture_worker_executable;
pub(crate) use registry_io::{
    begin_journaled_asset_write, commit_project_asset_write, committed_generation,
    project_import_service_for_project, register_project_source_asset,
    validate_asset_registry_for_project,
};
pub(crate) fn load_asset_registry(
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

    pub(crate) fn expected_generation_sha256(
        &self,
    ) -> Result<Option<acacia_asset::Sha256Digest>, EditorProjectError> {
        if self.changed {
            self.write
                .candidate_generation_sha256()
                .map(Some)
                .map_err(EditorProjectError::from)
        } else {
            Ok(self.write.base_generation_sha256().cloned())
        }
    }

    pub(crate) fn commit(
        self,
        service: &ProjectImportService,
    ) -> Result<Vec<AssetEntry>, EditorProjectError> {
        let Self {
            assets,
            write,
            changed,
        } = self;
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
        let Self {
            assets,
            write,
            changed,
        } = self;
        if changed {
            if let Err(error) = validate_asset_registry_for_project(service, write.registry()) {
                return Err(AssetRegistryRefreshFailure {
                    message: error.to_string(),
                    lease: Box::new(write.into_commit_lease()),
                });
            }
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
                    })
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
    let changed = reconcile_source_assets(project_dir, write.registry_mut(), service)?;
    let assets = asset_entries_from_write(service, project_dir, &write)?;
    Ok(PreparedAssetRegistryRefresh {
        assets,
        write,
        changed,
    })
}

pub(crate) fn load_asset_registry_with_scan(
    service: &ProjectImportService,
    project_dir: &Path,
    scan: AssetLifecycleScan,
) -> Result<Vec<AssetEntry>, EditorProjectError> {
    if scan == AssetLifecycleScan::Fast {
        return prepare_asset_registry_refresh(service, project_dir)?.commit(service);
    }
    let mut write = ProjectImportStore::begin_write(project_dir)?;
    let changed = reconcile_source_assets(project_dir, write.registry_mut(), service)?;
    let store = if changed {
        commit_project_asset_write(service, write)?
    } else if let Some(base_generation_sha256) = write.base_generation_sha256().cloned() {
        let store = write.open_generation(&base_generation_sha256)?;
        drop(write);
        store
    } else {
        drop(write);
        ProjectImportStore::open(project_dir)?
    };
    asset_entries_from_store(service, project_dir, &store, scan)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AssetLifecycleScan {
    Fast,
    Full,
}

#[derive(Clone, Copy)]
enum AssetLifecycleScanContext<'a> {
    Fast,
    Full(&'a HashSet<acacia_core::AssetId>),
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
const DIRECT_AUTHORED_ASSET_EXTENSIONS: &[&str] = &["cs", "css"];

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
) -> Result<bool, EditorProjectError> {
    service.validate_registry(registry)?;
    let assets_dir = project_dir.join("assets");
    if !assets_dir.is_dir() {
        return Ok(false);
    }
    let mut discovered = Vec::new();
    collect_source_asset_files(&assets_dir, service, &mut discovered)?;
    // `std::fs::read_dir` makes no ordering guarantee (it reflects raw
    // directory-entry order on the underlying filesystem, which varies by
    // machine/OS and even between runs). Sort by path so newly-discovered
    // source assets are registered in a deterministic order instead of
    // whatever order the OS happened to hand back - the registration order
    // here is what every downstream asset listing (editor UI, `GetAssets`,
    // `Search`, `Headless.Snapshot`) ultimately reflects.
    discovered.sort();
    let mut changed = false;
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

fn canonical_source_asset_type(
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
        Some("acacia") => Ok("Node".to_string()),
        Some("css") => Ok("CSS".to_string()),
        Some(extension) => Ok(acacia_asset::asset_type_for_path(extension).to_string()),
        None => Ok(acacia_asset::asset_type_for_path(registry_path).to_string()),
    }
}

fn collect_source_asset_files(
    dir: &Path,
    service: &ProjectImportService,
    out: &mut Vec<PathBuf>,
) -> Result<(), EditorProjectError> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if should_skip_asset_scan_path(&path) {
            continue;
        }
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            collect_source_asset_files(&path, service, out)?;
        } else if file_type.is_file() {
            // Skip generated C# (`*.g.cs`) - not authoring assets.
            if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".g.cs"))
            {
                continue;
            }
            if is_direct_authored_asset(&path) || service.has_importer_for_file(&path)? {
                out.push(path);
            }
        }
    }
    Ok(())
}

fn is_direct_authored_asset(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .is_some_and(|extension| DIRECT_AUTHORED_ASSET_EXTENSIONS.contains(&extension.as_str()))
}

fn should_skip_asset_scan_path(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            name.starts_with('.')
                || name.eq_ignore_ascii_case("obj")
                || name.eq_ignore_ascii_case("bin")
        })
}

pub(crate) fn import_project_file(
    service: &ProjectImportService,
    source_file: &Path,
    options: ProjectImportOptions,
) -> Result<ImportOutcome, ImportFailure> {
    let mut transaction = service.begin()?;
    let outcome = transaction.import_file_with_options(
        source_file,
        ImportOptions {
            force: options.force,
        },
    )?;
    transaction.commit()?;
    Ok(outcome)
}

/// The lowercased file extensions that have a registered importer for this
/// project's enabled engine packages. The editor shell's auto-import watcher
/// queries this once so it fires only for files an importer can actually handle
/// (models, textures, audio, ...), rather than hardcoding a list that would
/// drift from the importer registry.
pub fn project_importable_extensions(
    service: &ProjectImportService,
) -> Result<Vec<String>, EditorProjectError> {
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
    let catalog = service.catalog_snapshot()?;
    catalog.validate_registry(store.registry())?;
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
            AssetLifecycleScanContext::Fast,
        ),
        AssetLifecycleScan::Full => asset_entries_from_registry_with_context(
            project_dir,
            store.registry(),
            import_manifest,
            &catalog,
            AssetLifecycleScanContext::Full(
                stale_assets
                    .as_ref()
                    .expect("full lifecycle scan resolves stale assets"),
            ),
        ),
    }
}

fn asset_entries_from_write(
    service: &ProjectImportService,
    project_dir: &Path,
    write: &ProjectImportWrite,
) -> Result<Vec<AssetEntry>, EditorProjectError> {
    let catalog = service.catalog_snapshot()?;
    catalog.validate_registry(write.registry())?;
    let empty_manifest = ImportManifest::new(service.target().clone());
    let import_manifest = write.manifest(service.target()).unwrap_or(&empty_manifest);
    asset_entries_from_registry_with_context(
        project_dir,
        write.registry(),
        import_manifest,
        &catalog,
        AssetLifecycleScanContext::Fast,
    )
}

pub(crate) fn asset_entries_from_import_transaction(
    service: &ProjectImportService,
    project_dir: &Path,
    transaction: &ProjectImportTransaction<'_>,
) -> Result<Vec<AssetEntry>, EditorProjectError> {
    let catalog = service.catalog_snapshot()?;
    catalog.validate_registry(transaction.registry())?;
    asset_entries_from_registry_with_context(
        project_dir,
        transaction.registry(),
        transaction.manifest(),
        &catalog,
        AssetLifecycleScanContext::Fast,
    )
}

fn asset_entries_from_registry_with_context(
    project_dir: &Path,
    registry: &AssetRegistry,
    import_manifest: &ImportManifest,
    catalog: &ImporterCatalog,
    scan: AssetLifecycleScanContext<'_>,
) -> Result<Vec<AssetEntry>, EditorProjectError> {
    // The harvested data-asset schema is read once per registry rebuild and
    // reused for every entry.
    let data_manifest = load_data_asset_manifest(project_dir);
    registry
        .all_entries()
        .iter()
        .map(|entry| {
            asset_entry_from_registry_entry_with_context(
                project_dir,
                registry,
                catalog,
                entry,
                import_manifest,
                &data_manifest,
                scan,
            )
        })
        .collect()
}

/// Load the harvested data-asset schema from the editor's scripts-native output.
/// A missing or invalid manifest is not fatal here: the data inspector falls back
/// to a read-only hint, so a never-built project still lists its data assets.
pub(crate) fn load_data_asset_manifest(project_dir: &Path) -> DataAssetManifest {
    let scripts_native = project_dir.join(EDITOR_SCRIPT_OUTPUT_DIR);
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
    catalog.validate_registry(store.registry())?;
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
    asset_entry_from_registry_entry_with_context(
        project_dir,
        registry,
        &catalog,
        entry,
        import_manifest,
        data_manifest,
        scan,
    )
}

fn asset_entry_from_registry_entry_with_context(
    project_dir: &Path,
    registry: &AssetRegistry,
    catalog: &ImporterCatalog,
    entry: &RegistryEntry,
    import_manifest: &ImportManifest,
    data_manifest: &DataAssetManifest,
    scan: AssetLifecycleScanContext<'_>,
) -> Result<AssetEntry, EditorProjectError> {
    let path = entry.path().to_owned();
    let kind = entry.type_name().to_owned();
    let key = entry.key().to_string();
    let import_record = import_manifest.record_for_output(entry.id());
    let import_binding = super::import_settings::resolve_binding(catalog, entry)?;
    let lifecycle_state = asset_lifecycle_state(project_dir, registry, entry, import_record, scan)?;
    let import_action_sha256 = import_record
        .map(|record| record.action.sha256().to_string())
        .unwrap_or_default();
    // A data asset's concrete type (its `.acaciadata` `type` header) is the
    // ScriptableObject-style identity; surface it in the read-only Kind row so the
    // meta reads "WeaponStatsData (Data)" rather than the bare registry "Data".
    // Material `.acaciadata` files return `None` here (their type is the shader,
    // shown by the material section), so this never relabels a material.
    let data_type_name = data_type_name_for_entry(project_dir, &path);
    let kind_label = data_kind_label(&kind, data_type_name.as_deref());
    let mut inspector_fields = vec![
        InspectorField::new("Asset", "Id", entry.id().to_string()),
        InspectorField::new("Asset", "Kind", kind_label),
        InspectorField::new("Asset", "Path", path.clone()),
        InspectorField::new("Asset", "Key", key),
        InspectorField::new("Asset", "Labels", entry.labels().join(", ")),
        InspectorField::new("Import", "State", lifecycle_state.label()),
    ];
    inspector_fields.extend(super::import_settings::inspector_fields(
        import_binding.as_ref(),
    )?);
    inspector_fields.extend(super::import_inspection::inspector_fields(
        import_manifest.target(),
        import_binding.as_ref(),
        entry.id(),
        import_record,
    ));
    inspector_fields.extend(material_inspector_fields(project_dir, entry.path()));
    #[cfg(feature = "editor-package-acacia-animation")]
    inspector_fields.extend(animation_clip_inspector_fields(project_dir, entry.path()));
    inspector_fields.extend(data_inspector_fields(
        project_dir,
        entry.path(),
        data_manifest,
    ));
    inspector_fields.extend(video_inspector_fields(project_dir, entry.path(), &kind));
    #[cfg(feature = "editor-package-acacia-timeline")]
    inspector_fields.extend(timeline_inspector_fields(project_dir, entry.path()));

    let mut asset_entry = AssetEntry::new(
        entry.id().to_string(),
        asset_name(&path),
        kind,
        path.clone(),
    )
    .with_labels(entry.labels().to_vec())
    .with_lifecycle_state(lifecycle_state.clone())
    .with_import_action_sha256(import_action_sha256)
    .with_inspector_fields(inspector_fields);
    if let Some(type_name) = data_type_name {
        asset_entry = asset_entry.with_data_type_name(type_name);
    }
    Ok(asset_entry)
}

fn asset_lifecycle_state(
    project_dir: &Path,
    registry: &AssetRegistry,
    entry: &RegistryEntry,
    import_record: Option<&acacia_asset::ImportRecord>,
    scan: AssetLifecycleScanContext<'_>,
) -> Result<AssetLifecycleState, EditorProjectError> {
    let source_path = source_path_from_registry_path(entry.path());
    if resolve_asset_source_file(project_dir, &source_path)?.is_none() {
        return Ok(AssetLifecycleState::SourceMissing);
    }

    if import_record.is_none() {
        return Ok(AssetLifecycleState::Registered);
    }

    let stale_assets = match scan {
        AssetLifecycleScanContext::Fast => return Ok(AssetLifecycleState::Imported),
        AssetLifecycleScanContext::Full(stale_assets) => stale_assets,
    };
    let source_entry = registry
        .lookup_by_path(&source_path)
        .ok_or_else(|| acacia_asset::AssetRegistryError::NotFound(source_path.clone()))?;
    if source_entry.importer().is_none() {
        return Ok(AssetLifecycleState::ImportStale);
    }
    if stale_assets.contains(&source_entry.id()) {
        return Ok(AssetLifecycleState::ImportStale);
    }

    Ok(AssetLifecycleState::Imported)
}

#[cfg(test)]
#[path = "asset_lifecycle/tests.rs"]
mod dependency_index_tests;
