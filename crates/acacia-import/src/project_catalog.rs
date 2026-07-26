use std::path::{Path, PathBuf};

use acacia_asset::{ImportRole, ImportTarget};
use acacia_import_protocol::{
    ImportFailure, ImportFailureKind, ImportFailurePhase, NativeImporterArtifact,
    NativeImporterHostRole, WorkerInitialization, WorkerInitializationError,
};
use acacia_project::{
    manifest::{ManifestError, ProjectManifest},
    native_plugins::{prepare_host_importer_artifacts, NativePluginError},
};

use crate::pipeline::failure::project_failure;
use crate::registry::ImporterRegistry;
#[cfg(feature = "import-worker-fixtures")]
use crate::worker::validate_worker_executable;
use crate::worker::{resolve_worker_executable, WorkerStartupError};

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

    #[error(
        "native importer host role `{host_role}` does not match import target role `{target_role}`"
    )]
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
) -> Result<ImporterRegistry, ImportFailure> {
    project_importer_registry_result(
        project_dir,
        target,
        build_project_importer_registry(project_dir, role, target),
    )
}

#[cfg(feature = "import-worker-fixtures")]
pub(crate) fn project_importer_registry_with_worker(
    project_dir: &Path,
    role: HostPluginRole,
    target: &ImportTarget,
    executable: &Path,
) -> Result<ImporterRegistry, ImportFailure> {
    project_importer_registry_result(
        project_dir,
        target,
        build_project_importer_registry_with_worker(project_dir, role, target, executable),
    )
}

fn project_importer_registry_result(
    project_dir: &Path,
    target: &ImportTarget,
    result: Result<ImporterRegistry, ProjectImporterCatalogError>,
) -> Result<ImporterRegistry, ImportFailure> {
    result.map_err(|error| {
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
) -> Result<ImporterRegistry, ProjectImporterCatalogError> {
    let initialization = project_worker_initialization(project_dir, role, target)?;
    let executable = resolve_worker_executable()
        .map_err(|error| ProjectImporterCatalogError::ResolveWorker(error.to_string()))?;
    ImporterRegistry::start_worker(&executable, &initialization).map_err(Into::into)
}

#[cfg(feature = "import-worker-fixtures")]
fn build_project_importer_registry_with_worker(
    project_dir: &Path,
    role: HostPluginRole,
    target: &ImportTarget,
    executable: &Path,
) -> Result<ImporterRegistry, ProjectImporterCatalogError> {
    let initialization = project_worker_initialization(project_dir, role, target)?;
    let executable = validate_worker_executable(executable.to_path_buf())
        .map_err(|error| ProjectImporterCatalogError::ResolveWorker(error.to_string()))?;
    ImporterRegistry::start_worker(&executable, &initialization).map_err(Into::into)
}

fn project_worker_initialization(
    project_dir: &Path,
    role: HostPluginRole,
    target: &ImportTarget,
) -> Result<WorkerInitialization, ProjectImporterCatalogError> {
    validate_host_role(role, target)?;
    let manifest = ProjectManifest::load(project_dir)?;
    let engine_packages = manifest.resolve_engine_packages()?.enabled().to_vec();
    let host_artifacts = prepare_host_importer_artifacts(project_dir, &manifest, role)?;
    let artifact_role = match role {
        HostPluginRole::Client => NativeImporterHostRole::Client,
        HostPluginRole::Server => NativeImporterHostRole::Server,
    };
    let mut native_importers = host_artifacts
        .into_iter()
        .map(|artifact| {
            let library_path = artifact.path.to_str().ok_or_else(|| {
                ProjectImporterCatalogError::NonUtf8ArtifactPath {
                    artifact_key: artifact.key.clone(),
                    path: artifact.path.clone(),
                }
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
    let initialization = WorkerInitialization::new(
        manifest.engine.version,
        target.clone(),
        engine_packages,
        native_importers,
    )
    .map_err(ProjectImporterCatalogError::Initialization)?;
    Ok(initialization)
}

fn validate_host_role(
    host_role: HostPluginRole,
    target: &ImportTarget,
) -> Result<(), ProjectImporterCatalogError> {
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
mod tests {
    use super::*;
    use acacia_import_protocol::ImportFailureContext;

    #[test]
    fn project_registry_reports_preparation_failure_for_invalid_engine_identity() {
        let project = tempfile::tempdir().expect("project tempdir");
        std::fs::write(
            project.path().join("acacia.toml"),
            r#"
[project]
name = "invalid-engine"

[engine]
version = " invalid "

[engine.packages]
enabled = []
"#,
        )
        .expect("write project manifest");
        let target = ImportTarget::default();

        let failure =
            match project_importer_registry(project.path(), HostPluginRole::Client, &target) {
                Ok(_) => panic!("invalid engine identity must reject registry preparation"),
                Err(failure) => failure,
            };

        assert_eq!(failure.phase(), ImportFailurePhase::Preparation);
        assert_eq!(failure.kind(), ImportFailureKind::ImporterUnavailable);
        assert_eq!(failure.target(), &target);
        assert_eq!(
            failure.context(),
            &ImportFailureContext::Project {
                project_root: project.path().to_string_lossy().into_owned(),
            }
        );
        assert!(failure.message().contains("engine identity"));
    }

    #[test]
    fn project_registry_rejects_native_host_role_target_mismatch() {
        let project = tempfile::tempdir().expect("project tempdir");
        let target = ImportTarget::standard("linux", ImportRole::Server).unwrap();

        let failure =
            match project_importer_registry(project.path(), HostPluginRole::Client, &target) {
                Ok(_) => panic!("client native artifacts must not serve a server target"),
                Err(failure) => failure,
            };

        assert_eq!(failure.phase(), ImportFailurePhase::Preparation);
        assert_eq!(failure.kind(), ImportFailureKind::ImporterUnavailable);
        assert_eq!(failure.target(), &target);
        assert!(failure.message().contains("host role `client`"));
        assert!(failure.message().contains("target role `server`"));
    }
}
