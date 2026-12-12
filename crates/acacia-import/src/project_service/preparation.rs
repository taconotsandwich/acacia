use super::*;

#[derive(Clone, Debug, Default)]
pub struct ImportPreparationControl {
    pub deadline: Option<std::time::Instant>,
    pub canceled: Arc<std::sync::atomic::AtomicBool>,
    /// The import worker to start; `None` finds the one beside the running
    /// host.
    pub worker: Option<PathBuf>,
    /// What an import does when a step that read an import cache entry
    /// fails; `None` reads `[assets] import_cache_retry` from the project
    /// manifest.
    pub cache_retry: Option<acacia_project::manifest::ImportCacheRetry>,
}

impl ImportPreparationControl {
    pub(crate) fn deadline_for(&self, timeout: std::time::Duration) -> std::time::Instant {
        let operation = std::time::Instant::now()
            .checked_add(timeout)
            .expect("validated import timeout fits an instant");
        self.deadline.map_or(operation, |build| build.min(operation))
    }

    pub(crate) fn check(&self) -> Result<(), acacia_process_supervisor::ProcessRunError> {
        acacia_process_supervisor::check_cancellation("prepare project importers", self.deadline, &|| {
            self.canceled.load(std::sync::atomic::Ordering::Acquire)
        })
    }
}

impl ProjectImportService {
    /// Close this service's worker pool and observe all prior worker retirements.
    pub fn shutdown(&self) -> Result<(), ImportFailure> {
        let coordinator = self.recover_pipeline_for_reload();
        if let Some(pipeline) = coordinator.as_ref() {
            pipeline.shutdown().map_err(|error| {
                self.catalog_failure(ImportFailureKind::ImporterUnavailable, &error)
                    .with_process(error)
            })?;
        }
        Ok(())
    }

    pub fn open_editor(
        project_root: impl AsRef<Path>,
        registry_validation_mode: RegistryValidationMode,
        control: ImportPreparationControl,
    ) -> Result<Self, ImportFailure> {
        let target = ImportTarget::editor();
        Self::open_with_registry_validation_mode(
            project_root,
            HostPluginRole::Client,
            &target,
            registry_validation_mode,
            control,
        )
    }

    pub fn open(
        project_root: impl AsRef<Path>,
        role: HostPluginRole,
        target: &ImportTarget,
    ) -> Result<Self, ImportFailure> {
        Self::open_with_registry_validation_mode(
            project_root,
            role,
            target,
            RegistryValidationMode::Strict,
            ImportPreparationControl::default(),
        )
    }

    pub fn open_with_registry_validation_mode(
        project_root: impl AsRef<Path>,
        role: HostPluginRole,
        target: &ImportTarget,
        registry_validation_mode: RegistryValidationMode,
        control: ImportPreparationControl,
    ) -> Result<Self, ImportFailure> {
        Self::open_with_managed_importers(project_root, role, target, registry_validation_mode, control, None)
    }

    pub fn open_with_managed_importers(
        project_root: impl AsRef<Path>,
        role: HostPluginRole,
        target: &ImportTarget,
        registry_validation_mode: RegistryValidationMode,
        control: ImportPreparationControl,
        managed_importers: Option<acacia_import_protocol::ManagedImporterRuntime>,
    ) -> Result<Self, ImportFailure> {
        Self::build(
            project_root.as_ref(),
            role,
            target.clone(),
            ImporterRegistryFactory::Project {
                control,
                managed_importers,
            },
            registry_validation_mode,
        )
    }
}
