use std::path::{Path, PathBuf};
use std::sync::Arc;

use acacia_asset::{ImportTarget, RuntimeRole};
#[cfg(feature = "import-worker-fixtures")]
use acacia_import_protocol::WorkerInitialization;
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase, ManagedImporterRuntime};

use super::ImportPreparationControl;
use super::action_cache::{CacheSettings, resolve_project_cache_settings};
use crate::pipeline::ImportBatchCancellation;
use crate::pipeline::failure::project_failure;
use crate::project_catalog::project_importer_registry;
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
        cache_retry: acacia_project::manifest::ImportCacheRetry,
    },
}

impl ImporterRegistryFactory {
    /// The token of a batch that ends when the caller's preparation control is
    /// canceled.
    pub(super) fn batch_cancellation(&self) -> ImportBatchCancellation {
        match self {
            Self::Project { control, .. } => ImportBatchCancellation::from_flag(Arc::clone(&control.canceled)),
            #[cfg(feature = "import-worker-fixtures")]
            Self::Fixture { .. } => ImportBatchCancellation::new(),
        }
    }

    pub(super) fn cache_settings(
        &self,
        project_root: &Path,
        target: &ImportTarget,
    ) -> Result<CacheSettings, ImportFailure> {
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
                resolve_project_cache_settings(project_root, target, control.cache_retry)
            }
            #[cfg(feature = "import-worker-fixtures")]
            Self::Fixture { cache_retry, .. } => Ok(CacheSettings {
                action_cache: None,
                retry: *cache_retry,
            }),
        }
    }

    pub(super) fn create(
        &self,
        project_root: &Path,
        role: RuntimeRole,
        target: &ImportTarget,
    ) -> Result<ImporterRegistry, ImportFailure> {
        match self {
            Self::Project {
                control,
                managed_importers,
            } => project_importer_registry(project_root, role, target, control, managed_importers.as_ref()),
            #[cfg(feature = "import-worker-fixtures")]
            Self::Fixture {
                executable,
                initialization,
                config,
                ..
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

pub(super) fn canonical_project_root(project_root: &Path, target: &ImportTarget) -> Result<PathBuf, ImportFailure> {
    project_root.canonicalize().map_err(|error| {
        project_failure(
            project_root,
            target,
            ImportFailurePhase::Preparation,
            ImportFailureKind::IO,
            error,
        )
    })
}
