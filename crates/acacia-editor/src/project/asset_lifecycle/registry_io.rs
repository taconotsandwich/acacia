use std::path::Path;

use acacia_asset::{AssetRegistry, ImportTarget, ProjectImportStore, ProjectImportWrite};
use acacia_core::AssetId;
use acacia_import::{HostPluginRole, ImportFailure, ProjectImportService};

use super::super::EditorProjectError;

pub(crate) fn project_import_service_for_project(
    project_dir: &Path,
) -> Result<ProjectImportService, EditorProjectError> {
    let target = ImportTarget::default();
    // The editor target and the client host role are not in tension:
    // `HostPluginRole` only decides whether importer plugins are built for a
    // dedicated server, and the editor is not one. Every non-server role loads
    // the same importer set.
    Ok(project_import_service_for_project_target(
        project_dir,
        HostPluginRole::Client,
        &target,
    )?)
}

/// Import the editor's own target once, when the store has no manifest for it.
///
/// A project imported by `acacia import` carries a manifest for the shipping
/// role it was asked for and nothing for the editor's target. The editor reads
/// only its own target, so on such a project every imported asset resolves to
/// nothing: the hierarchy expands into stubs and the viewport comes up empty.
/// Producing the missing manifest on open is what makes a CLI-imported project
/// openable at all. A project that already has the manifest pays one store
/// read.
///
/// Returns how many assets the pass actually imported, which is zero both when
/// the manifest was already there and when the project has nothing to import.
pub(crate) fn import_editor_target_if_absent(
    service: &ProjectImportService,
    project_dir: &Path,
) -> Result<usize, EditorProjectError> {
    let store = ProjectImportStore::open(project_dir)?;
    if store.manifest(service.target()).is_some() {
        return Ok(0);
    }
    drop(store);
    let outcomes = service.import_all()?;
    Ok(outcomes
        .iter()
        .filter(|outcome| !outcome.is_skipped())
        .count())
}

pub(crate) fn project_import_service_for_project_target(
    project_dir: &Path,
    role: HostPluginRole,
    target: &ImportTarget,
) -> Result<ProjectImportService, ImportFailure> {
    #[cfg(not(any(test, feature = "import-worker-fixtures")))]
    {
        ProjectImportService::open(project_dir, role, target)
    }
    #[cfg(any(test, feature = "import-worker-fixtures"))]
    {
        let executable = fixture_worker_executable();
        ProjectImportService::open_with_worker(project_dir, role, target, &executable)
    }
}

#[cfg(any(test, feature = "import-worker-fixtures"))]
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
    service: &ProjectImportService,
    registry: &mut AssetRegistry,
    relative_path: &str,
    type_name: impl Into<String>,
) -> Result<AssetId, EditorProjectError> {
    let type_name = type_name.into();
    let source_path = Path::new(relative_path);
    if service.has_importer_for_file(source_path)? {
        Ok(service.register_imported_source(registry, relative_path, type_name)?)
    } else {
        Ok(registry.register_authored_source(relative_path, type_name)?)
    }
}

pub(crate) fn validate_asset_registry_for_project(
    service: &ProjectImportService,
    registry: &AssetRegistry,
) -> Result<(), EditorProjectError> {
    service.validate_registry(registry)?;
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
    service: &ProjectImportService,
    write: ProjectImportWrite,
) -> Result<ProjectImportStore, EditorProjectError> {
    validate_asset_registry_for_project(service, write.registry())?;
    Ok(write.commit()?)
}
