use std::path::{Path, PathBuf};
use std::sync::Arc;

use acacia_asset::ImportTarget;
#[cfg(feature = "import-worker-fixtures")]
use acacia_import_protocol::WorkerInitialization;
use acacia_import_protocol::{
    ImportFailure, ImportFailureKind, ImportFailurePhase, ManagedImporterRuntime,
};

use super::ImportPreparationControl;
use super::action_cache::resolve_project_action_cache;
use crate::action_cache::ActionCacheTransport;
use crate::pipeline::failure::project_failure;
use crate::project_catalog::{HostPluginRole, project_importer_registry};
use crate::registry::ImporterRegistry;
#[cfg(feature = "import-worker-fixtures")]
use crate::worker::WorkerPoolConfig;

#[derive(Clone)]
pub(super) enum ImporterRegistryFactory {
    Project {
        control: ImportPreparationControl,
        managed_importers: Option<ManagedImporterRuntime>,
    },
    #[cfg(feature = "import-worker-fixtures")]
    Fixture {
        executable: PathBuf,
        initialization: Box<WorkerInitialization>,
        config: WorkerPoolConfig,
    },
}

impl ImporterRegistryFactory {
    pub(super) fn action_cache(
        &self,
        project_root: &Path,
        target: &ImportTarget,
    ) -> Result<Option<Arc<dyn ActionCacheTransport>>, ImportFailure> {
        match self {
            Self::Project { control, .. } => {
                control.check().map_err(|error| {
                    project_failure(
                        project_root,
                        target,
                        ImportFailurePhase::Preparation,
                        ImportFailureKind::ImporterUnavailable,
                        &error,
                    )
                    .with_process(error)
                })?;
                resolve_project_action_cache(project_root, target)
            }
            #[cfg(feature = "import-worker-fixtures")]
            Self::Fixture { .. } => Ok(None),
        }
    }

    pub(super) fn create(
        &self,
        project_root: &Path,
        role: HostPluginRole,
        target: &ImportTarget,
    ) -> Result<ImporterRegistry, ImportFailure> {
        match self {
            Self::Project {
                control,
                managed_importers,
            } => project_importer_registry(
                project_root,
                role,
                target,
                control,
                managed_importers.as_ref(),
            ),
            #[cfg(feature = "import-worker-fixtures")]
            Self::Fixture {
                executable,
                initialization,
                config,
            } => ImporterRegistry::start_worker_with_config(
                executable,
                initialization,
                *config,
                ImportPreparationControl::default(),
            )
            .map_err(|error| {
                project_failure(
                    project_root,
                    target,
                    ImportFailurePhase::Preparation,
                    ImportFailureKind::ImporterUnavailable,
                    error,
                )
            }),
        }
    }
}

pub(super) fn canonical_project_root(
    project_root: &Path,
    target: &ImportTarget,
) -> Result<PathBuf, ImportFailure> {
    project_root.canonicalize().map_err(|error| {
        project_failure(
            project_root,
            target,
            ImportFailurePhase::Preparation,
            ImportFailureKind::Io,
            error,
        )
    })
}
