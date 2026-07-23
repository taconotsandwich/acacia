use std::path::Path;

use acacia_asset::AssetRegistry;
use acacia_core::AssetId;
use acacia_import::{project_importer_registry, HostPluginRole, ImporterRegistry};
use acacia_project::manifest::ProjectManifest;

use super::super::paths::write_project_file_atomically;
use super::super::EditorProjectError;

pub(crate) fn importer_registry_for_project(
    project_dir: &Path,
) -> Result<ImporterRegistry, EditorProjectError> {
    let manifest = ProjectManifest::load(project_dir)?;
    let packages = manifest.resolve_engine_packages()?;
    project_importer_registry(project_dir, &manifest, HostPluginRole::Client, |package| {
        packages.contains(package)
    })
    .map_err(Into::into)
}

pub(crate) fn register_project_source_asset(
    project_dir: &Path,
    registry: &mut AssetRegistry,
    relative_path: &str,
    type_name: impl Into<String>,
) -> Result<AssetId, EditorProjectError> {
    let type_name = type_name.into();
    let importers = importer_registry_for_project(project_dir)?;
    let source_path = project_dir.join(relative_path);
    if importers.has_importer_for_file(&source_path) {
        Ok(importers.register_imported_source(registry, relative_path, type_name)?)
    } else {
        Ok(registry.register_authored_source(relative_path, type_name)?)
    }
}

pub(crate) fn validate_asset_registry_for_project(
    project_dir: &Path,
    registry: &AssetRegistry,
) -> Result<(), EditorProjectError> {
    importer_registry_for_project(project_dir)?.validate_registry(registry)?;
    Ok(())
}

pub(crate) fn read_asset_registry(
    registry_path: &Path,
) -> Result<AssetRegistry, EditorProjectError> {
    let project_dir = project_dir_for_registry_path(registry_path)?;
    let registry = if registry_path.exists() {
        AssetRegistry::from_toml(&std::fs::read_to_string(registry_path)?)?
    } else {
        AssetRegistry::new()
    };
    validate_asset_registry_for_project(project_dir, &registry)?;
    Ok(registry)
}

pub(crate) fn write_asset_registry(
    registry_path: &Path,
    registry: &AssetRegistry,
) -> Result<(), EditorProjectError> {
    let project_dir = project_dir_for_registry_path(registry_path)?;
    validate_asset_registry_for_project(project_dir, registry)?;
    write_project_file_atomically(registry_path, registry.to_toml()?.as_bytes())?;
    Ok(())
}

fn project_dir_for_registry_path(registry_path: &Path) -> Result<&Path, EditorProjectError> {
    registry_path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or_else(|| EditorProjectError::InvalidPath(registry_path.to_string_lossy().to_string()))
}
