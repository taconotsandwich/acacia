use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_asset::{
    project_import_cache_dir, project_import_manifest_path,
    registry::{AssetRegistry, RegistryEntry},
    ImportManifest, PlatformProfile,
};
use acacia_import::{compute_input_fingerprint, ImportOptions, ImportOutcome, ImporterRegistry};
use acacia_project::manifest::ProjectManifest;

use crate::data_fields::DataAssetManifest;
use crate::state::{AssetEntry, AssetLifecycleState, EditorState, InspectorField};

#[cfg(feature = "editor-package-acacia-animation")]
use super::animation::animation_clip_inspector_fields;
use super::asset_import::{ProjectImportOptions, ProjectImportOutcome};
use super::data_inspector::{data_inspector_fields, data_kind_label, data_type_name_for_entry};
use super::import_inspector::import_inspector_fields;
use super::material_inspector::material_inspector_fields;
use super::paths::{
    asset_name, infer_asset_kind, normalize_asset_path, registry_from_entries,
    resolve_asset_source_file, source_path_from_registry_path, write_project_file_atomically,
};
use super::scripts::EDITOR_SCRIPT_OUTPUT_DIR;
#[cfg(feature = "editor-package-acacia-timeline")]
use super::timeline::timeline_inspector_fields;
use super::video_inspector::video_inspector_fields;
use super::EditorProjectError;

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
    let (mut registry, mut changed) = read_asset_registry_canonicalized(&registry_path)?;
    if reconcile_source_assets(project_dir, &mut registry)? {
        changed = true;
    }
    if changed {
        write_asset_registry(&registry_path, &registry)?;
    }
    asset_entries_from_registry(project_dir, &registry, scan)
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

/// Source asset extensions registered directly into the registry (no import
/// pipeline). Binary/imported assets (textures, meshes, fbx) are intentionally
/// excluded - they are registered by [`import_project_file`].
const SOURCE_ASSET_EXTENSIONS: &[&str] = &[
    "cs",
    "acaciadata",
    "acacia",
    "acacia-material",
    "html",
    "css",
];

/// Reconcile the registry with the project's `assets/` tree: register any
/// source asset files that exist on disk but are absent from the registry, and
/// stamp canonical source-asset metadata where the editor owns that contract.
/// This mirrors Unity's `AssetDatabase.Refresh` so files created outside the
/// editor (or by an older scaffold) become visible/attachable. Returns whether
/// the registry was modified.
fn reconcile_source_assets(
    project_dir: &Path,
    registry: &mut AssetRegistry,
) -> Result<bool, EditorProjectError> {
    let assets_dir = project_dir.join("assets");
    if !assets_dir.is_dir() {
        return Ok(false);
    }
    let mut discovered = Vec::new();
    collect_source_asset_files(&assets_dir, &mut discovered)?;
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
        match canonical_source_asset_type(&relative) {
            Some(type_name) => {
                if registry
                    .lookup_by_path(&relative)
                    .and_then(|entry| entry.type_name.as_deref())
                    != Some(type_name)
                {
                    registry.register_with_type(&relative, type_name);
                    changed = true;
                }
            }
            None => {
                if registry.lookup_by_path(&relative).is_none() {
                    registry.register(&relative);
                    changed = true;
                }
            }
        }
    }
    Ok(changed)
}

fn canonical_source_asset_type(path: &str) -> Option<&'static str> {
    match Path::new(path).extension().and_then(|value| value.to_str()) {
        Some("acacia") => Some("Node"),
        Some("css") => Some("CSS"),
        _ => None,
    }
}

fn collect_source_asset_files(
    dir: &Path,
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
            collect_source_asset_files(&path, out)?;
        } else if file_type.is_file() {
            // Skip generated C# (`*.g.cs`) - not authoring assets.
            if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".g.cs"))
            {
                continue;
            }
            let is_source = path
                .extension()
                .and_then(|value| value.to_str())
                .is_some_and(|ext| SOURCE_ASSET_EXTENSIONS.contains(&ext));
            if is_source {
                out.push(path);
            }
        }
    }
    Ok(())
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
) -> Result<ProjectImportOutcome, EditorProjectError> {
    let cache_dir = project_import_cache_dir(project_dir);
    let registry_path = project_dir.join("assets.registry");
    let manifest_path = project_import_manifest_path(project_dir);
    let (registry, changed) = read_asset_registry_canonicalized(&registry_path)?;
    if changed {
        write_asset_registry(&registry_path, &registry)?;
    }
    let mut pipeline = importer_registry_for_project(project_dir, PlatformProfile::default())?
        .into_pipeline(project_dir, &cache_dir);
    pipeline.load_state_from_paths(&registry_path, &manifest_path)?;
    let outcome = pipeline.import_file_with_options(
        source_file,
        ImportOptions {
            force: options.force,
            importer_id: options.importer_id,
        },
    )?;
    pipeline.save_state_to_paths(&registry_path, &manifest_path)?;
    Ok(project_import_outcome(outcome))
}

/// The lowercased file extensions that have a registered importer for this
/// project's enabled engine packages. The editor shell's auto-import watcher
/// queries this once so it fires only for files an importer can actually handle
/// (models, textures, audio, ...), rather than hardcoding a list that would
/// drift from the importer registry.
pub fn project_importable_extensions(
    project_dir: &Path,
) -> Result<Vec<String>, EditorProjectError> {
    let registry = importer_registry_for_project(project_dir, PlatformProfile::default())?;
    let mut extensions: Vec<String> = registry
        .descriptors()
        .into_iter()
        .flat_map(|descriptor| descriptor.extensions)
        .map(|extension| extension.to_lowercase())
        .collect();
    extensions.sort();
    extensions.dedup();
    Ok(extensions)
}

pub fn project_import_dependency_index(
    project_dir: &Path,
) -> Result<HashMap<String, Vec<String>>, EditorProjectError> {
    let registry = importer_registry_for_project(project_dir, PlatformProfile::default())?;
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

    let mut owners_by_input = HashMap::<String, Vec<String>>::new();
    for source in sources {
        if !registry.has_importer_for_file(&source) {
            continue;
        }
        let Some(source_path) = project_relative_import_path(project_dir, &source) else {
            continue;
        };
        let importer = registry.get_for_file(&source);
        for input in importer.input_files_for(&source, project_dir) {
            let Some(input_path) = project_relative_import_path(project_dir, &input) else {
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

fn importer_registry_for_project(
    project_dir: &Path,
    profile: PlatformProfile,
) -> Result<ImporterRegistry, EditorProjectError> {
    let manifest = ProjectManifest::load(project_dir)?;
    let packages = manifest.resolve_engine_packages()?;
    Ok(ImporterRegistry::with_profile_and_filter(
        profile,
        |package| packages.contains(package),
    ))
}

fn project_import_outcome(outcome: ImportOutcome) -> ProjectImportOutcome {
    ProjectImportOutcome {
        asset_id: outcome.asset_id,
        importer_id: outcome.importer_id,
        source_path: outcome.source_path,
        skipped: outcome.skipped,
    }
}

pub(crate) fn read_asset_registry(
    registry_path: &Path,
) -> Result<AssetRegistry, EditorProjectError> {
    Ok(read_asset_registry_canonicalized(registry_path)?.0)
}

fn read_asset_registry_canonicalized(
    registry_path: &Path,
) -> Result<(AssetRegistry, bool), EditorProjectError> {
    if !registry_path.exists() {
        return Ok((AssetRegistry::new(), false));
    }

    let registry = AssetRegistry::from_toml(&std::fs::read_to_string(registry_path)?)?;
    canonicalize_editor_asset_registry(registry)
}

pub(crate) fn write_asset_registry(
    registry_path: &Path,
    registry: &AssetRegistry,
) -> Result<(), EditorProjectError> {
    write_project_file_atomically(registry_path, registry.to_toml()?.as_bytes())?;
    Ok(())
}

fn canonicalize_editor_asset_registry(
    registry: AssetRegistry,
) -> Result<(AssetRegistry, bool), EditorProjectError> {
    let mut changed = false;
    let mut entries = registry.all_entries().to_vec();
    for entry in &mut entries {
        let Some(key) = entry.key.as_ref() else {
            continue;
        };
        if key.scheme() != "project" {
            continue;
        }
        let mut canonical_path = key.path_without_scheme().to_string();
        if let Some(fragment) = key.fragment() {
            canonical_path.push('#');
            canonical_path.push_str(fragment);
        }
        if entry.path != canonical_path {
            entry.path = canonical_path;
            changed = true;
        }
    }
    if changed {
        Ok((registry_from_entries(entries)?, true))
    } else {
        Ok((registry, false))
    }
}

pub(crate) fn asset_entries_from_registry(
    project_dir: &Path,
    registry: &AssetRegistry,
    scan: AssetLifecycleScan,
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
            asset_entry_from_registry_entry(
                project_dir,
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
    entry: &RegistryEntry,
    import_manifest: &ImportManifest,
    data_manifest: &DataAssetManifest,
    scan: AssetLifecycleScan,
) -> Result<AssetEntry, EditorProjectError> {
    let path = entry.path.clone();
    let kind = entry
        .type_name
        .clone()
        .unwrap_or_else(|| infer_asset_kind(&path).to_string());
    let key = entry
        .key
        .as_ref()
        .map(ToString::to_string)
        .unwrap_or_default();
    let lifecycle_state = asset_lifecycle_state(project_dir, entry, import_manifest, scan)?;
    let import_fingerprint = import_manifest
        .get_for_profile(entry.id, &PlatformProfile::default().name)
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
        InspectorField::new("Asset", "Id", entry.id.to_string()),
        InspectorField::new("Asset", "Kind", kind_label),
        InspectorField::new("Asset", "Path", path.clone()),
        InspectorField::new("Asset", "Key", key),
        InspectorField::new("Asset", "Labels", entry.labels.join(", ")),
        InspectorField::new("Import", "State", lifecycle_state.label()),
    ];
    inspector_fields.extend(material_inspector_fields(project_dir, &entry.path));
    #[cfg(feature = "editor-package-acacia-animation")]
    inspector_fields.extend(animation_clip_inspector_fields(project_dir, &entry.path));
    inspector_fields.extend(data_inspector_fields(
        project_dir,
        &entry.path,
        data_manifest,
    ));
    inspector_fields.extend(import_inspector_fields(project_dir, &entry.path));
    inspector_fields.extend(video_inspector_fields(project_dir, &entry.path, &kind));
    #[cfg(feature = "editor-package-acacia-timeline")]
    inspector_fields.extend(timeline_inspector_fields(project_dir, &entry.path));

    let mut asset_entry =
        AssetEntry::new(entry.id.to_string(), asset_name(&path), kind, path.clone())
            .with_labels(entry.labels.clone())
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
    entry: &RegistryEntry,
    import_manifest: &ImportManifest,
    scan: AssetLifecycleScan,
) -> Result<AssetLifecycleState, EditorProjectError> {
    let source_path = source_path_from_registry_path(&entry.path);
    let Some(source_file) = resolve_asset_source_file(project_dir, &source_path)? else {
        return Ok(AssetLifecycleState::SourceMissing);
    };

    let active_profile = PlatformProfile::default();
    let Some(manifest_entry) = import_manifest.get_for_profile(entry.id, &active_profile.name)
    else {
        return Ok(AssetLifecycleState::Registered);
    };

    if scan == AssetLifecycleScan::Fast {
        return Ok(AssetLifecycleState::Imported);
    }

    let importers = importer_registry_for_project(project_dir, active_profile.clone())?;
    if !importers.has_importer_for_file(&source_file) {
        return Ok(AssetLifecycleState::Imported);
    }

    let importer = importers.get_for_file(&source_file);
    let input_files = importer.input_files_for(&source_file, project_dir);
    let importer_fingerprint_salt = importer.fingerprint_salt(&source_file)?;
    let current_fingerprint = compute_input_fingerprint(
        &source_file,
        &input_files,
        &importer_fingerprint_salt,
        &active_profile,
    )?;
    if current_fingerprint == manifest_entry.input_fingerprint {
        Ok(AssetLifecycleState::Imported)
    } else {
        Ok(AssetLifecycleState::ImportStale)
    }
}

pub(crate) fn read_import_manifest(
    project_dir: &Path,
) -> Result<ImportManifest, EditorProjectError> {
    for manifest_path in [
        project_import_manifest_path(project_dir),
        // Legacy location the pre-fix `acacia import-model` wrote to; kept so
        // assets imported by older CLI builds still read as imported.
        project_dir.join(".acacia-cache/import.manifest"),
    ] {
        if manifest_path.exists() {
            let contents = std::fs::read_to_string(manifest_path)?;
            if let Ok(manifest) = ImportManifest::from_toml(&contents) {
                return Ok(manifest);
            }
        }
    }
    Ok(ImportManifest::new())
}

#[cfg(test)]
mod dependency_index_tests {
    use super::*;
    use acacia_asset::{AssetRegistryError, ImportContext, ImportResult, Importer};
    use acacia_import::CopyImporter;

    struct DependencyImporter;

    impl Importer for DependencyImporter {
        fn extensions(&self) -> &[&str] {
            &["watchmodel"]
        }

        fn import(&self, _ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
            panic!("dependency index tests do not import assets")
        }

        fn input_files_for(&self, _source: &Path, asset_dir: &Path) -> Vec<PathBuf> {
            vec![asset_dir.join("assets/shared.bin")]
        }
    }

    #[test]
    fn dependency_index_includes_missing_inputs_and_every_owner() {
        let project_dir = tempfile::tempdir().expect("create project temp dir");
        let assets_dir = project_dir.path().join("assets");
        std::fs::create_dir_all(&assets_dir).expect("create assets dir");
        std::fs::write(assets_dir.join("first.watchmodel"), "first").expect("write first source");
        std::fs::write(assets_dir.join("second.watchmodel"), "second")
            .expect("write second source");

        let mut registry = ImporterRegistry::new(CopyImporter);
        registry.register(DependencyImporter);

        let index = import_dependency_index_for_registry(project_dir.path(), &registry)
            .expect("build dependency index");

        assert_eq!(
            index.get("assets/shared.bin"),
            Some(&vec![
                "assets/first.watchmodel".to_string(),
                "assets/second.watchmodel".to_string(),
            ])
        );
    }
}
