use super::*;

impl ProjectImportService {
    pub fn reload_importers(&self) -> Result<(), ImportFailure> {
        self.reload_with_factory(|_| Ok(()))
    }

    pub fn reload_managed_importers(
        &self,
        runtime: Option<acacia_import_protocol::ManagedImporterRuntime>,
    ) -> Result<(), ImportFailure> {
        self.reload_with_factory(|factory| match factory {
            ImporterRegistryFactory::Project {
                managed_importers, ..
            } => {
                *managed_importers = runtime;
                Ok(())
            }
            #[cfg(feature = "import-worker-fixtures")]
            ImporterRegistryFactory::Fixture { .. } => Err(self.catalog_failure(
                ImportFailureKind::InvalidInput,
                "a fixture catalog cannot configure project managed importers",
            )),
        })
    }

    fn reload_with_factory(
        &self,
        configure: impl FnOnce(&mut ImporterRegistryFactory) -> Result<(), ImportFailure>,
    ) -> Result<(), ImportFailure> {
        let _reload = self
            .inner
            .reload
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut factory = self
            .inner
            .factory
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        configure(&mut factory)?;
        self.make_unavailable(self.catalog_failure(
            ImportFailureKind::ImporterUnavailable,
            "project importer catalog is reloading",
        ));
        let action_cache = match factory.action_cache(&self.inner.project_root, &self.inner.target)
        {
            Ok(action_cache) => action_cache,
            Err(error) => {
                self.make_unavailable(error.clone());
                return Err(error);
            }
        };
        let registry = match factory.create(
            &self.inner.project_root,
            self.inner.role,
            &self.inner.target,
        ) {
            Ok(registry) => registry,
            Err(error) => {
                self.make_unavailable(error.clone());
                return Err(error);
            }
        };
        let store = match ProjectImportStore::begin_write(&self.inner.project_root) {
            Ok(store) => store,
            Err(error) => {
                let failure = self.catalog_failure(ImportFailureKind::StoreRejected, error);
                self.make_unavailable(failure.clone());
                return Err(failure);
            }
        };
        let validation = match self.inner.registry_validation_mode {
            RegistryValidationMode::Strict => registry.validate_registry(store.registry()),
            RegistryValidationMode::TolerateUnbound => registry
                .catalog()
                .validate_registry_tolerating_unbound(store.registry())
                .map(|_| ()),
        };
        if let Err(error) = validation {
            let failure = self.catalog_failure(ImportFailureKind::StoreRejected, error);
            drop(store);
            self.make_unavailable(failure.clone());
            return Err(failure);
        }
        drop(store);
        let catalog = registry.catalog().clone();
        let pipeline = ImportPipeline::with_importer_registry_and_validation_mode(
            &self.inner.project_root,
            registry,
            action_cache,
            self.inner.registry_validation_mode,
        );
        let mut coordinator = self.recover_pipeline_for_reload();
        let mut state = self.recover_catalog_for_reload();
        *coordinator = Some(pipeline);
        *state = CatalogState::Available(catalog);
        drop(state);
        drop(coordinator);
        self.inner.pipeline.clear_poison();
        self.inner.catalog.clear_poison();
        self.inner.reload.clear_poison();
        Ok(())
    }
}
