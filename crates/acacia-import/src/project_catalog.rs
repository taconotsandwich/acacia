use std::path::{Path, PathBuf};

use acacia_asset::{AssetKey, ImportRole, ImportTarget};
use acacia_import_protocol::{
    ImportFailure, ImportFailureKind, ImportFailurePhase, ManagedImporterRuntime, NativeImporterArtifact,
    NativeImporterHostRole, WorkerInitialization, WorkerInitializationError,
};
use acacia_project::{
    manifest::{ManifestError, ProjectManifest},
    native_plugins::{NativePluginError, prepare_host_importer_artifacts},
};

use crate::pipeline::failure::project_failure;
use crate::project_service::ImportPreparationControl;
use crate::registry::ImporterRegistry;
use crate::worker::{WorkerStartupError, resolve_worker_executable, validate_worker_executable};

pub use acacia_project::native_plugins::HostPluginRole;

#[derive(Debug, thiserror::Error)]
enum ProjectImporterCatalogError {
    #[error("failed to load project importer manifest: {0}")]
    Manifest(#[from] ManifestError),

    #[error(transparent)]
    NativePlugin(#[from] NativePluginError),

    #[error("native importer artifact '{artifact_key}' path is not UTF-8: {path}")]
    NonUtf8ArtifactPath { artifact_key: String, path: PathBuf },

    #[error("native importer artifact '{artifact_key}' is invalid: {source}")]
    NativeArtifact {
        artifact_key: String,
        source: WorkerInitializationError,
    },

    #[error("project import worker initialization is invalid: {0}")]
    Initialization(WorkerInitializationError),

    #[error("failed to resolve the project import worker: {0}")]
    ResolveWorker(String),

    #[error("native importer host role `{host_role}` does not match import target role `{target_role}`")]
    PluginRoleTargetMismatch {
        host_role: &'static str,
        target_role: &'static str,
    },

    #[error(transparent)]
    StartWorker(#[from] WorkerStartupError),
}

pub(crate) fn project_importer_registry(
    project_dir: &Path,
    role: HostPluginRole,
    target: &ImportTarget,
    control: &ImportPreparationControl,
    managed_importers: Option<&ManagedImporterRuntime>,
) -> Result<ImporterRegistry, ImportFailure> {
    project_importer_registry_result(
        project_dir,
        target,
        build_project_importer_registry(project_dir, role, target, control, managed_importers),
    )
}

fn project_importer_registry_result(
    project_dir: &Path,
    target: &ImportTarget,
    result: Result<ImporterRegistry, ProjectImporterCatalogError>,
) -> Result<ImporterRegistry, ImportFailure> {
    result.map_err(|error| {
        if let ProjectImporterCatalogError::NativePlugin(NativePluginError::Process(process))
        | ProjectImporterCatalogError::StartWorker(WorkerStartupError::Process(process)) = error
        {
            return project_failure(
                project_dir,
                target,
                ImportFailurePhase::Preparation,
                ImportFailureKind::ImporterUnavailable,
                &process,
            )
            .with_process(process);
        }
        project_failure(
            project_dir,
            target,
            ImportFailurePhase::Preparation,
            ImportFailureKind::ImporterUnavailable,
            error,
        )
    })
}

fn build_project_importer_registry(
    project_dir: &Path,
    role: HostPluginRole,
    target: &ImportTarget,
    control: &ImportPreparationControl,
    managed_importers: Option<&ManagedImporterRuntime>,
) -> Result<ImporterRegistry, ProjectImporterCatalogError> {
    let initialization = project_worker_initialization(project_dir, role, target, control)?;
    let initialization = match managed_importers {
        Some(runtime) => initialization.with_managed_importers(runtime.clone()),
        None => initialization,
    };
    let executable = match &control.worker {
        Some(worker) => validate_worker_executable(worker.clone()),
        None => resolve_worker_executable(),
    }
    .map_err(|error| ProjectImporterCatalogError::ResolveWorker(error.to_string()))?;
    ImporterRegistry::start_worker(&executable, &initialization, control.clone()).map_err(Into::into)
}

fn project_worker_initialization(
    project_dir: &Path,
    role: HostPluginRole,
    target: &ImportTarget,
    control: &ImportPreparationControl,
) -> Result<WorkerInitialization, ProjectImporterCatalogError> {
    control.check().map_err(NativePluginError::from)?;
    validate_host_role(role, target)?;
    let manifest = ProjectManifest::load(project_dir)?;
    let engine_packages = manifest.resolve_engine_packages()?.enabled().to_vec();
    let host_artifacts = prepare_host_importer_artifacts(project_dir, &manifest, role, control.deadline, &|| {
        control.canceled.load(std::sync::atomic::Ordering::Acquire)
    })?;
    let artifact_role = match role {
        HostPluginRole::Client => NativeImporterHostRole::Client,
        HostPluginRole::Server => NativeImporterHostRole::Server,
    };
    let mut native_importers = host_artifacts
        .into_iter()
        .map(|artifact| {
            let library_path =
                artifact
                    .path
                    .to_str()
                    .ok_or_else(|| ProjectImporterCatalogError::NonUtf8ArtifactPath {
                        artifact_key: artifact.key.clone(),
                        path: artifact.path.clone(),
                    })?;
            NativeImporterArtifact::new(
                artifact.key.clone(),
                artifact.package_name,
                artifact_role,
                library_path,
                artifact.library_sha256,
            )
            .map_err(|source| ProjectImporterCatalogError::NativeArtifact {
                artifact_key: artifact.key,
                source,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    native_importers.sort_by(|left, right| left.artifact_key().cmp(right.artifact_key()));
    let script_crates = script_crates_below_assets(project_dir, &manifest);
    let initialization = WorkerInitialization::new(
        manifest.engine.version,
        target.clone(),
        engine_packages,
        native_importers,
    )
    .map_err(ProjectImporterCatalogError::Initialization)?
    .with_script_crates(script_crates);
    Ok(initialization)
}

/// The directory key of every native plugin crate inside the project's assets.
///
/// Each crate directory resolves as the plugin build resolves it. A crate
/// elsewhere, such as an app crate at the project root that holds the assets,
/// has no files among the assets to keep out of import.
fn script_crates_below_assets(project_dir: &Path, manifest: &ProjectManifest) -> Vec<AssetKey> {
    let Ok(assets) = project_dir.join("assets").canonicalize() else {
        return Vec::new();
    };
    manifest
        .native_plugins
        .values()
        .filter_map(|plugin| project_dir.join(plugin.crate_path()?).canonicalize().ok())
        .filter_map(|crate_dir| {
            let relative = crate_dir.strip_prefix(&assets).ok()?.to_str()?;
            if relative.is_empty() {
                return None;
            }
            AssetKey::project(format!("assets/{relative}")).ok()
        })
        .collect()
}

fn validate_host_role(host_role: HostPluginRole, target: &ImportTarget) -> Result<(), ProjectImporterCatalogError> {
    let matches = match host_role {
        HostPluginRole::Client => {
            matches!(target.role(), ImportRole::Editor | ImportRole::Client)
        }
        HostPluginRole::Server => target.role() == ImportRole::Server,
    };
    if matches {
        Ok(())
    } else {
        Err(ProjectImporterCatalogError::PluginRoleTargetMismatch {
            host_role: match host_role {
                HostPluginRole::Client => "client",
                HostPluginRole::Server => "server",
            },
            target_role: target.role().as_str(),
        })
    }
}

#[cfg(test)]
#[path = "tests/project_catalog/mod.rs"]
mod tests;
