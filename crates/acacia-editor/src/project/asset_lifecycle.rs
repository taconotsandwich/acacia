use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_asset::{
    import_record_outputs_are_valid, project_import_cache_dir, project_import_manifest_path,
    registry::{AssetRegistry, RegistryEntry},
    ImportManifest, ImportTarget, ImportValidateSettingsRequest,
};
use acacia_import::{
    compose_importer_fingerprint_salt, compute_input_fingerprint, ImportOptions, ImportOutcome,
    ImporterRegistry,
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
pub(crate) use registry_io::{
    importer_registry_for_project, read_asset_registry, register_project_source_asset,
    validate_asset_registry_for_project, write_asset_registry,
};
#[path = "asset_lifecycle/import_analysis.rs"]
mod import_analysis;
use import_analysis::project_analyze_request;

pub(crate) fn load_asset_registry(
    project_dir: &Path,
) -> Result<Vec<AssetEntry>, EditorProjectError> {
    load_asset_registry_with_scan(project_dir, AssetLifecycleScan::Fast)
}

pub(crate) fn load_asset_registry_with_scan(
    project_dir: &Path,
    scan: AssetLifecycleScan,
) -> Result<Vec<AssetEntry>, EditorProjectError> {
    let registry_path = project_dir.join("assets.registry");
    let mut registry = read_asset_registry(&registry_path)?;
    let importers = importer_registry_for_project(project_dir)?;
    let mut changed = false;
    if reconcile_source_assets(project_dir, &mut registry, &importers)? {
        changed = true;
    }
    if changed {
        write_asset_registry(&registry_path, &registry)?;
    }
    let scan_context = match scan {
        AssetLifecycleScan::Fast => AssetLifecycleScanContext::Fast,
        AssetLifecycleScan::Full => AssetLifecycleScanContext::Full(&importers),
    };
    asset_entries_from_registry_with_context(project_dir, &registry, scan_context)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AssetLifecycleScan {
    Fast,
    Full,
}

#[derive(Clone, Copy)]
enum AssetLifecycleScanContext<'a> {
    Fast,
    Full(&'a ImporterRegistry),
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
/// project's package-filtered [`ImporterRegistry`].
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
    importers: &ImporterRegistry,
) -> Result<bool, EditorProjectError> {
    importers.validate_registry(registry)?;
    let assets_dir = project_dir.join("assets");
    if !assets_dir.is_dir() {
        return Ok(false);
    }
    let mut discovered = Vec::new();
    collect_source_asset_files(&assets_dir, importers, &mut discovered)?;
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
            importers.register_imported_source(registry, &relative, type_name)?;
            changed = true;
        }
    }
    importers.validate_registry(registry)?;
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
    importers: &ImporterRegistry,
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
            collect_source_asset_files(&path, importers, out)?;
        } else if file_type.is_file() {
            // Skip generated C# (`*.g.cs`) - not authoring assets.
            if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".g.cs"))
            {
                continue;
            }
            if is_direct_authored_asset(&path) || importers.has_importer_for_file(&path) {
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
    project_dir: &Path,
    source_file: &Path,
    options: ProjectImportOptions,
) -> Result<ImportOutcome, EditorProjectError> {
    let cache_dir = project_import_cache_dir(project_dir);
    let assets_dir = project_dir.join("assets");
    let registry_path = project_dir.join("assets.registry");
    let manifest_path = project_import_manifest_path(project_dir);
    let mut pipeline =
        importer_registry_for_project(project_dir)?.into_pipeline(&assets_dir, &cache_dir);
    pipeline.load_state_from_paths(&registry_path, &manifest_path)?;
    let outcome = pipeline.import_file_with_options(
        source_file,
        ImportOptions {
            force: options.force,
        },
    )?;
    pipeline.save_state_to_paths(&registry_path, &manifest_path)?;
    Ok(outcome)
}

/// The lowercased file extensions that have a registered importer for this
/// project's enabled engine packages. The editor shell's auto-import watcher
/// queries this once so it fires only for files an importer can actually handle
/// (models, textures, audio, ...), rather than hardcoding a list that would
/// drift from the importer registry.
pub fn project_importable_extensions(
    project_dir: &Path,
) -> Result<Vec<String>, EditorProjectError> {
    let registry = importer_registry_for_project(project_dir)?;
    let mut extensions: Vec<String> = registry
        .catalog()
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
    project_dir: &Path,
) -> Result<HashMap<String, Vec<String>>, EditorProjectError> {
    let registry = importer_registry_for_project(project_dir)?;
    import_dependency_index_for_registry(project_dir, &registry)
}

fn import_dependency_index_for_registry(
    project_dir: &Path,
    registry: &ImporterRegistry,
) -> Result<HashMap<String, Vec<String>>, EditorProjectError> {
    let assets_dir = project_dir.join("assets");
    if !assets_dir.is_dir() {
        return Ok(HashMap::new());
    }

    let mut sources = Vec::new();
    collect_importable_files(&assets_dir, &mut sources)?;
    sources.sort();
    let registry_path = project_dir.join("assets.registry");
    let asset_registry = if registry_path.exists() {
        AssetRegistry::from_toml(&std::fs::read_to_string(registry_path)?)?
    } else {
        AssetRegistry::new()
    };
    registry.validate_registry(&asset_registry)?;

    let mut owners_by_input = HashMap::<String, Vec<String>>::new();
    for source in sources {
        if !registry.has_importer_for_file(&source) {
            continue;
        }
        let Some(source_path) = project_relative_import_path(project_dir, &source) else {
            continue;
        };
        let entry = asset_registry
            .lookup_by_path(&source_path)
            .ok_or_else(|| acacia_asset::AssetRegistryError::NotFound(source_path.clone()))?;
        let binding = entry.importer().ok_or_else(|| {
            acacia_asset::AssetRegistryError::Import(format!(
                "importable source '{source_path}' is missing its importer binding"
            ))
        })?;
        let importer = registry
            .resolve_by_id(binding.importer_id())
            .map_err(|error| acacia_asset::AssetRegistryError::Import(error.to_string()))?;
        importer.validate_settings(&ImportValidateSettingsRequest {
            settings: binding.settings().clone(),
        })?;
        let request = project_analyze_request(
            project_dir,
            &asset_registry,
            &source_path,
            &source,
            binding.settings().clone(),
            ImportTarget::default(),
        )?;
        let analysis = importer.analyze(&request)?;
        analysis
            .validate_for(&request)
            .map_err(acacia_asset::AssetRegistryError::from)?;
        for input in analysis
            .fingerprint_inputs()
            .iter()
            .chain(analysis.claimed_sources())
        {
            let Some(input_path) = project_relative_import_path(project_dir, input) else {
                continue;
            };
            if input_path != source_path {
                owners_by_input
                    .entry(input_path)
                    .or_default()
                    .push(source_path.clone());
            }
        }
    }

    for owners in owners_by_input.values_mut() {
        owners.sort();
        owners.dedup();
    }
    Ok(owners_by_input)
}

fn collect_importable_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), EditorProjectError> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with('.'))
        {
            continue;
        }
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            collect_importable_files(&path, out)?;
        } else if file_type.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

fn project_relative_import_path(project_dir: &Path, path: &Path) -> Option<String> {
    let relative = match path.strip_prefix(project_dir) {
        Ok(relative) => relative,
        Err(_) if path.is_relative() => path,
        Err(_) => return None,
    };
    normalize_asset_path(&relative.to_string_lossy()).ok()
}

pub(crate) fn asset_entries_from_registry(
    project_dir: &Path,
    registry: &AssetRegistry,
    scan: AssetLifecycleScan,
) -> Result<Vec<AssetEntry>, EditorProjectError> {
    let importers = importer_registry_for_project(project_dir)?;
    importers.validate_registry(registry)?;
    match scan {
        AssetLifecycleScan::Fast => asset_entries_from_registry_with_context(
            project_dir,
            registry,
            AssetLifecycleScanContext::Fast,
        ),
        AssetLifecycleScan::Full => asset_entries_from_registry_with_context(
            project_dir,
            registry,
            AssetLifecycleScanContext::Full(&importers),
        ),
    }
}

fn asset_entries_from_registry_with_context(
    project_dir: &Path,
    registry: &AssetRegistry,
    scan: AssetLifecycleScanContext<'_>,
) -> Result<Vec<AssetEntry>, EditorProjectError> {
    let import_manifest = read_import_manifest(project_dir)?;
    // The harvested data-asset schema is read once per registry rebuild (mirroring
    // the import manifest) and reused for every entry. A missing/invalid manifest
    // degrades to an empty schema, so data assets still render - just with the
    // "run Build Scripts" hint instead of editable rows.
    let data_manifest = load_data_asset_manifest(project_dir);
    registry
        .all_entries()
        .iter()
        .map(|entry| {
            asset_entry_from_registry_entry_with_context(
                project_dir,
                registry,
                entry,
                &import_manifest,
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
    project_dir: &Path,
    registry: &AssetRegistry,
    entry: &RegistryEntry,
    import_manifest: &ImportManifest,
    data_manifest: &DataAssetManifest,
    scan: AssetLifecycleScan,
) -> Result<AssetEntry, EditorProjectError> {
    let importers = importer_registry_for_project(project_dir)?;
    importers.validate_registry(registry)?;
    match scan {
        AssetLifecycleScan::Fast => asset_entry_from_registry_entry_with_context(
            project_dir,
            registry,
            entry,
            import_manifest,
            data_manifest,
            AssetLifecycleScanContext::Fast,
        ),
        AssetLifecycleScan::Full => asset_entry_from_registry_entry_with_context(
            project_dir,
            registry,
            entry,
            import_manifest,
            data_manifest,
            AssetLifecycleScanContext::Full(&importers),
        ),
    }
}

fn asset_entry_from_registry_entry_with_context(
    project_dir: &Path,
    registry: &AssetRegistry,
    entry: &RegistryEntry,
    import_manifest: &ImportManifest,
    data_manifest: &DataAssetManifest,
    scan: AssetLifecycleScanContext<'_>,
) -> Result<AssetEntry, EditorProjectError> {
    let path = entry.path().to_owned();
    let kind = entry.type_name().to_owned();
    let key = entry.key().to_string();
    let lifecycle_state =
        asset_lifecycle_state(project_dir, registry, entry, import_manifest, scan)?;
    let import_fingerprint = import_manifest
        .record_for_output(entry.id(), &ImportTarget::default().cache_key())
        .map(|manifest_entry| manifest_entry.input_fingerprint.clone())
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
    .with_import_fingerprint(import_fingerprint)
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
    import_manifest: &ImportManifest,
    scan: AssetLifecycleScanContext<'_>,
) -> Result<AssetLifecycleState, EditorProjectError> {
    let source_path = source_path_from_registry_path(entry.path());
    let Some(source_file) = resolve_asset_source_file(project_dir, &source_path)? else {
        return Ok(AssetLifecycleState::SourceMissing);
    };

    let target = ImportTarget::default();
    let Some(import_record) = import_manifest.record_for_output(entry.id(), &target.cache_key())
    else {
        return Ok(AssetLifecycleState::Registered);
    };

    let importers = match scan {
        AssetLifecycleScanContext::Fast => return Ok(AssetLifecycleState::Imported),
        AssetLifecycleScanContext::Full(importers) => importers,
    };
    let source_entry = registry
        .lookup_by_path(&source_path)
        .ok_or_else(|| acacia_asset::AssetRegistryError::NotFound(source_path.clone()))?;
    importers.validate_registry_entry(source_entry)?;
    let Some(binding) = source_entry.importer() else {
        return Ok(AssetLifecycleState::ImportStale);
    };

    let metadata = importers
        .catalog_entry_by_id(binding.importer_id())
        .map_err(|error| acacia_asset::AssetRegistryError::Import(error.to_string()))?
        .metadata()
        .clone();
    let importer = importers
        .resolve_by_id(binding.importer_id())
        .map_err(|error| acacia_asset::AssetRegistryError::Import(error.to_string()))?;
    if import_record.importer_id != metadata.id
        || import_record.algorithm_version != metadata.algorithm_version
    {
        return Ok(AssetLifecycleState::ImportStale);
    }
    importer.validate_settings(&ImportValidateSettingsRequest {
        settings: binding.settings().clone(),
    })?;
    let request = project_analyze_request(
        project_dir,
        registry,
        &source_path,
        &source_file,
        binding.settings().clone(),
        target.clone(),
    )?;
    let analysis = importer.analyze(&request)?;
    analysis
        .validate_for(&request)
        .map_err(acacia_asset::AssetRegistryError::from)?;
    let importer_fingerprint_salt =
        compose_importer_fingerprint_salt(&metadata, binding.settings(), analysis.identity_salt());
    let current_fingerprint = compute_input_fingerprint(
        &source_file,
        analysis.fingerprint_inputs(),
        &importer_fingerprint_salt,
        &target,
    )?;
    if current_fingerprint != import_record.input_fingerprint {
        return Ok(AssetLifecycleState::ImportStale);
    }

    let dependencies_match = import_record.dependency_snapshots.iter().all(|snapshot| {
        import_manifest
            .output_for_profile(snapshot.asset_id, &target.cache_key())
            .map(|output| output.output_hash.as_str())
            == snapshot.output_hash.as_deref()
    });
    if !dependencies_match
        || !import_record_outputs_are_valid(&project_import_cache_dir(project_dir), import_record)?
    {
        return Ok(AssetLifecycleState::ImportStale);
    }

    Ok(AssetLifecycleState::Imported)
}

pub(crate) fn read_import_manifest(
    project_dir: &Path,
) -> Result<ImportManifest, EditorProjectError> {
    let manifest_path = project_import_manifest_path(project_dir);
    if manifest_path.exists() {
        let contents = std::fs::read_to_string(manifest_path)?;
        return Ok(ImportManifest::from_toml(&contents)?);
    }
    Ok(ImportManifest::new())
}

#[cfg(test)]
#[path = "asset_lifecycle/tests.rs"]
mod dependency_index_tests;
