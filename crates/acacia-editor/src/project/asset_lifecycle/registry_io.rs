use std::path::Path;

use acacia_asset::{AssetRegistry, ImportTarget, ProjectImportStore, ProjectImportWrite};
use acacia_core::AssetId;
#[cfg(not(test))]
use acacia_import::project_importer_registry;
#[cfg(test)]
use acacia_import::project_importer_registry_with_worker;
use acacia_import::{HostPluginRole, ImportFailure, ImporterRegistry};

use super::super::EditorProjectError;

pub(crate) fn importer_registry_for_project(
    project_dir: &Path,
) -> Result<ImporterRegistry, EditorProjectError> {
    let target = ImportTarget::default();
    Ok(importer_registry_for_project_target(
        project_dir,
        HostPluginRole::Client,
        &target,
    )?)
}

pub(crate) fn importer_registry_for_project_target(
    project_dir: &Path,
    role: HostPluginRole,
    target: &ImportTarget,
) -> Result<ImporterRegistry, ImportFailure> {
    #[cfg(not(test))]
    {
        project_importer_registry(project_dir, role, target)
    }
    #[cfg(test)]
    {
        let executable = fixture_worker_executable();
        project_importer_registry_with_worker(project_dir, role, target, &executable)
    }
}

#[cfg(test)]
pub(crate) fn fixture_worker_executable() -> std::path::PathBuf {
    let executable = std::path::PathBuf::from(
        std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
            .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the prebuilt fixture worker"),
    );
    assert!(
        executable.is_absolute(),
        "ACACIA_IMPORT_FIXTURE_WORKER_PATH must be absolute"
    );
    executable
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

fn ensure_project_import_generation(
    project_dir: &Path,
) -> Result<acacia_asset::Sha256Digest, EditorProjectError> {
    let store = ProjectImportStore::open(project_dir)?;
    if let Some(generation) = store.generation_sha256() {
        return Ok(generation.clone());
    }
    let store = ProjectImportStore::begin_write(project_dir)?.commit()?;
    store
        .generation_sha256()
        .cloned()
        .ok_or_else(|| EditorProjectError::InvalidPath(project_dir.display().to_string()))
}

pub(crate) fn begin_journaled_asset_write(
    project_dir: &Path,
) -> Result<(ProjectImportWrite, acacia_asset::Sha256Digest), EditorProjectError> {
    ensure_project_import_generation(project_dir)?;
    let write = ProjectImportStore::begin_write(project_dir)?;
    let generation = write
        .base_generation_sha256()
        .cloned()
        .ok_or_else(|| EditorProjectError::InvalidPath(project_dir.display().to_string()))?;
    Ok((write, generation))
}

pub(crate) fn committed_generation(
    store: &ProjectImportStore,
) -> Result<acacia_asset::Sha256Digest, EditorProjectError> {
    store
        .generation_sha256()
        .cloned()
        .ok_or_else(|| EditorProjectError::InvalidPath(store.root().display().to_string()))
}

pub(crate) fn commit_project_asset_write(
    project_dir: &Path,
    write: ProjectImportWrite,
) -> Result<ProjectImportStore, EditorProjectError> {
    validate_asset_registry_for_project(project_dir, write.registry())?;
    Ok(write.commit()?)
}
