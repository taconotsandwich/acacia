use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

use acacia_asset::{
    AssetRegistry, ImportTarget, ImporterCatalog, ImporterSettings, ProjectImportStore,
    Sha256Digest,
};
use acacia_core::AssetId;
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use crate::pipeline::failure::project_failure;
use crate::pipeline::{
    ImportBatchCancellation, ImportBatchCompletion, ImportBatchProgress, ImportOptions,
    ImportOutcome, ImportPipeline, PublishedImportGraph, RegistryValidationMode,
};
use crate::project_catalog::HostPluginRole;
#[cfg(feature = "import-worker-fixtures")]
use crate::worker::WorkerPoolConfig;

#[cfg(feature = "import-worker-fixtures")]
use acacia_import_protocol::WorkerInitialization;

mod progress;
use progress::ProjectImportBatch;
mod action_cache;
mod factory;
use factory::{canonical_project_root, ImporterRegistryFactory};
mod transaction;
pub use transaction::ProjectImportTransaction;

#[derive(Clone)]
pub struct ProjectImportService {
    inner: Arc<ProjectImportServiceInner>,
}

impl std::fmt::Debug for ProjectImportService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ProjectImportService")
            .field("project_root", &self.inner.project_root)
            .field("target", &self.inner.target)
            .field("role", &self.inner.role)
            .finish_non_exhaustive()
    }
}

struct ProjectImportServiceInner {
    project_root: PathBuf,
    asset_dir: PathBuf,
    target: ImportTarget,
    role: HostPluginRole,
    registry_validation_mode: RegistryValidationMode,
    factory: ImporterRegistryFactory,
    reload: Mutex<()>,
    pipeline: Mutex<Option<ImportPipeline>>,
    catalog: RwLock<CatalogState>,
}

enum CatalogState {
    Available(ImporterCatalog),
    Unavailable(ImportFailure),
}

impl ProjectImportService {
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
        )
    }

    pub fn open_with_registry_validation_mode(
        project_root: impl AsRef<Path>,
        role: HostPluginRole,
        target: &ImportTarget,
        registry_validation_mode: RegistryValidationMode,
    ) -> Result<Self, ImportFailure> {
        Self::build(
            project_root.as_ref(),
            role,
            target.clone(),
            ImporterRegistryFactory::Project,
            registry_validation_mode,
        )
    }

    #[cfg(feature = "import-worker-fixtures")]
    pub fn open_with_worker(
        project_root: impl AsRef<Path>,
        role: HostPluginRole,
        target: &ImportTarget,
        executable: &Path,
    ) -> Result<Self, ImportFailure> {
        Self::open_with_worker_and_registry_validation_mode(
            project_root,
            role,
            target,
            executable,
            RegistryValidationMode::Strict,
        )
    }

    #[cfg(feature = "import-worker-fixtures")]
    pub fn open_with_worker_and_registry_validation_mode(
        project_root: impl AsRef<Path>,
        role: HostPluginRole,
        target: &ImportTarget,
        executable: &Path,
        registry_validation_mode: RegistryValidationMode,
    ) -> Result<Self, ImportFailure> {
        Self::build(
            project_root.as_ref(),
            role,
            target.clone(),
            ImporterRegistryFactory::ProjectWithWorker(executable.to_path_buf()),
            registry_validation_mode,
        )
    }

    #[cfg(feature = "import-worker-fixtures")]
    pub(crate) fn fixture(
        project_root: impl AsRef<Path>,
        executable: &Path,
        initialization: &WorkerInitialization,
        config: WorkerPoolConfig,
    ) -> Result<Self, ImportFailure> {
        Self::fixture_with_registry_validation_mode(
            project_root,
            executable,
            initialization,
            config,
            RegistryValidationMode::Strict,
        )
    }

    #[cfg(feature = "import-worker-fixtures")]
    pub(crate) fn fixture_with_registry_validation_mode(
        project_root: impl AsRef<Path>,
        executable: &Path,
        initialization: &WorkerInitialization,
        config: WorkerPoolConfig,
        registry_validation_mode: RegistryValidationMode,
    ) -> Result<Self, ImportFailure> {
        let role = if initialization.target().role() == acacia_asset::ImportRole::Server {
            HostPluginRole::Server
        } else {
            HostPluginRole::Client
        };
        Self::build(
            project_root.as_ref(),
            role,
            initialization.target().clone(),
            ImporterRegistryFactory::Fixture {
                executable: executable.to_path_buf(),
                initialization: initialization.clone(),
                config,
            },
            registry_validation_mode,
        )
    }

    fn build(
        project_root: &Path,
        role: HostPluginRole,
        target: ImportTarget,
        factory: ImporterRegistryFactory,
        registry_validation_mode: RegistryValidationMode,
    ) -> Result<Self, ImportFailure> {
        let project_root = canonical_project_root(project_root, &target)?;
        let action_cache = factory.action_cache(&project_root, &target)?;
        let registry = factory.create(&project_root, role, &target)?;
        let catalog = registry.catalog().clone();
        let pipeline = ImportPipeline::with_importer_registry_and_validation_mode(
            &project_root,
            registry,
            action_cache,
            registry_validation_mode,
        );
        Ok(Self {
            inner: Arc::new(ProjectImportServiceInner {
                asset_dir: project_root.join("assets"),
                project_root,
                target,
                role,
                registry_validation_mode,
                factory,
                reload: Mutex::new(()),
                pipeline: Mutex::new(Some(pipeline)),
                catalog: RwLock::new(CatalogState::Available(catalog)),
            }),
        })
    }

    pub fn project_root(&self) -> &Path {
        &self.inner.project_root
    }

    pub fn asset_dir(&self) -> &Path {
        &self.inner.asset_dir
    }

    pub fn target(&self) -> &ImportTarget {
        &self.inner.target
    }

    pub fn role(&self) -> HostPluginRole {
        self.inner.role
    }

    /// The project's registry paths this service's mode tolerates skipping.
    ///
    /// Named here is an entry binding an importer no enabled package provides
    /// -- the one defect `TolerateUnbound` forgives -- so a caller can say
    /// which assets will never import and why. `Strict` tolerates nothing, so
    /// its list is empty and such a registry fails validation instead. The
    /// question is about the project's committed registry, not about whatever
    /// this service last imported, so every open gets the same answer.
    pub fn skipped_unbound_asset_paths(&self) -> Result<Vec<String>, ImportFailure> {
        if self.inner.registry_validation_mode == RegistryValidationMode::Strict {
            return Ok(Vec::new());
        }
        let catalog = self.available_catalog()?;
        let store = ProjectImportStore::open(&self.inner.project_root)
            .map_err(|error| self.catalog_failure(ImportFailureKind::StoreRejected, error))?;
        catalog
            .validate_registry_tolerating_unbound(store.registry())
            .map_err(|error| self.catalog_failure(ImportFailureKind::StoreRejected, error))
    }

    pub fn catalog_snapshot(&self) -> Result<ImporterCatalog, ImportFailure> {
        self.available_catalog()
    }

    pub fn has_importer_for_file(&self, path: &Path) -> Result<bool, ImportFailure> {
        Ok(self
            .available_catalog()?
            .default_binding_for_source(path)
            .is_ok())
    }

    pub fn register_imported_source(
        &self,
        registry: &mut AssetRegistry,
        path: &str,
        type_name: impl Into<String>,
    ) -> Result<AssetId, ImportFailure> {
        self.available_catalog()?
            .register_imported_source(registry, path, type_name)
            .map_err(|error| self.catalog_failure(ImportFailureKind::InvalidInput, error))
    }

    /// Check a registry against this service's catalog, under the mode the
    /// service was opened with.
    ///
    /// `Strict` rejects a registry the catalog cannot fully account for.
    /// `TolerateUnbound` forgives exactly one classification -- an entry bound
    /// to an importer no enabled package provides -- because a project may
    /// legitimately carry an asset for a package it does not enable, and that
    /// does not make the store unreadable. Every other defect still errors.
    pub fn validate_registry(&self, registry: &AssetRegistry) -> Result<(), ImportFailure> {
        let catalog = self.available_catalog()?;
        match self.inner.registry_validation_mode {
            RegistryValidationMode::Strict => catalog.validate_registry(registry),
            RegistryValidationMode::TolerateUnbound => catalog
                .validate_registry_tolerating_unbound(registry)
                .map(|_| ()),
        }
        .map_err(|error| self.catalog_failure(ImportFailureKind::StoreRejected, error))
    }

    pub fn prepare_generation_activation(
        &self,
        expected_generation_sha256: &Sha256Digest,
        generation_sha256: &Sha256Digest,
    ) -> Result<ProjectGenerationActivation<'_>, ImportFailure> {
        let reload = self.inner.reload.lock().map_err(|_| {
            self.catalog_failure(
                ImportFailureKind::ImporterUnavailable,
                "project importer reload lock is poisoned; reload importers before retrying",
            )
        })?;
        let pipeline = self.lock_pipeline()?;
        if pipeline.is_none() {
            return Err(self.unavailable_failure());
        }
        let catalog = self.available_catalog()?;
        let write = ProjectImportStore::begin_write(&self.inner.project_root)
            .map_err(|error| self.publication_failure(ImportFailureKind::StoreRejected, error))?;
        write
            .require_base_generation(expected_generation_sha256)
            .map_err(|error| self.publication_failure(ImportFailureKind::StoreRejected, error))?;
        let candidate = write
            .open_generation(generation_sha256)
            .map_err(|error| self.publication_failure(ImportFailureKind::StoreRejected, error))?;
        catalog
            .validate_registry(candidate.registry())
            .map_err(|error| self.publication_failure(ImportFailureKind::StoreRejected, error))?;
        Ok(ProjectGenerationActivation {
            _reload: reload,
            _pipeline: pipeline,
            write: Some(write),
            candidate,
            catalog,
            expected_generation_sha256: expected_generation_sha256.clone(),
            generation_sha256: generation_sha256.clone(),
            project_root: self.inner.project_root.clone(),
            target: self.inner.target.clone(),
        })
    }

    pub fn begin(&self) -> Result<ProjectImportTransaction<'_>, ImportFailure> {
        let mut pipeline = self.lock_pipeline()?;
        let Some(coordinator) = pipeline.as_mut() else {
            return Err(self.unavailable_failure());
        };
        coordinator.load_state()?;
        let baseline_registry = coordinator.registry().clone();
        let baseline_manifest = coordinator.manifest().clone();
        Ok(ProjectImportTransaction {
            pipeline,
            baseline_registry: Some(baseline_registry),
            baseline_manifest: Some(baseline_manifest),
            finished: false,
        })
    }

    pub fn import_all(&self) -> Result<Vec<ImportOutcome>, ImportFailure> {
        let cancellation = ImportBatchCancellation::new();
        match self.import_all_with_progress(&cancellation, |_| {})? {
            ImportBatchCompletion::Published { outcomes, .. } => Ok(outcomes),
            ImportBatchCompletion::Cancelled => {
                unreachable!("a fresh import-all cancellation token cannot be cancelled")
            }
        }
    }

    pub fn import_all_with_progress(
        &self,
        cancellation: &ImportBatchCancellation,
        mut progress: impl FnMut(ImportBatchProgress),
    ) -> Result<ImportBatchCompletion, ImportFailure> {
        self.import_batch_with_progress(ProjectImportBatch::All, cancellation, &mut progress)
    }

    pub fn import_files_with_progress(
        &self,
        paths: &[PathBuf],
        options: ImportOptions,
        cancellation: &ImportBatchCancellation,
        mut progress: impl FnMut(ImportBatchProgress),
    ) -> Result<ImportBatchCompletion, ImportFailure> {
        self.import_batch_with_progress(
            ProjectImportBatch::Files { paths, options },
            cancellation,
            &mut progress,
        )
    }

    pub fn import_file(&self, path: &Path) -> Result<ImportOutcome, ImportFailure> {
        self.import_file_with_options(path, ImportOptions::default())
    }

    pub fn import_file_with_options(
        &self,
        path: &Path,
        options: ImportOptions,
    ) -> Result<ImportOutcome, ImportFailure> {
        let mut transaction = self.begin()?;
        let outcome = transaction.import_file_with_options(path, options)?;
        transaction.commit()?;
        Ok(outcome)
    }

    pub fn configure_importer_settings(
        &self,
        path: &Path,
        settings: ImporterSettings,
    ) -> Result<AssetId, ImportFailure> {
        let mut transaction = self.begin()?;
        let id = transaction.configure_importer_settings(path, settings)?;
        transaction.commit()?;
        Ok(id)
    }

    pub fn dependency_index(&self) -> Result<BTreeMap<String, Vec<String>>, ImportFailure> {
        let generation = ProjectImportStore::open(&self.inner.project_root)
            .map_err(|error| self.publication_failure(ImportFailureKind::StoreRejected, error))?;
        Ok(generation
            .manifest(&self.inner.target)
            .map(dependency_index_from_manifest)
            .unwrap_or_default())
    }

    pub fn dependency_index_for_generation(
        &self,
        generation_sha256: &Sha256Digest,
    ) -> Result<BTreeMap<String, Vec<String>>, ImportFailure> {
        let generation =
            ProjectImportStore::open_generation(&self.inner.project_root, generation_sha256)
                .map_err(|error| {
                    self.publication_failure(ImportFailureKind::StoreRejected, error)
                })?;
        Ok(generation
            .manifest(&self.inner.target)
            .map(dependency_index_from_manifest)
            .unwrap_or_default())
    }

    pub fn stale_assets(&self) -> Result<Vec<AssetId>, ImportFailure> {
        let mut transaction = self.begin()?;
        transaction.stale_assets()
    }

    pub fn reload_importers(&self) -> Result<(), ImportFailure> {
        let _reload = self
            .inner
            .reload
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.make_unavailable(self.catalog_failure(
            ImportFailureKind::ImporterUnavailable,
            "project importer catalog is reloading",
        ));
        let action_cache = match self
            .inner
            .factory
            .action_cache(&self.inner.project_root, &self.inner.target)
        {
            Ok(action_cache) => action_cache,
            Err(error) => {
                self.make_unavailable(error.clone());
                return Err(error);
            }
        };
        let registry = match self.inner.factory.create(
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

    fn available_catalog(&self) -> Result<ImporterCatalog, ImportFailure> {
        let state = self.inner.catalog.read().map_err(|_| {
            self.catalog_failure(
                ImportFailureKind::ImporterUnavailable,
                "project importer catalog lock is poisoned; reload importers before retrying",
            )
        })?;
        match &*state {
            CatalogState::Available(catalog) => Ok(catalog.clone()),
            CatalogState::Unavailable(failure) => Err(failure.clone()),
        }
    }

    fn unavailable_failure(&self) -> ImportFailure {
        match self.inner.catalog.read() {
            Ok(state) => match &*state {
                CatalogState::Available(_) => self.catalog_failure(
                    ImportFailureKind::ImporterUnavailable,
                    "project import service has no active coordinator",
                ),
                CatalogState::Unavailable(failure) => failure.clone(),
            },
            Err(_) => self.catalog_failure(
                ImportFailureKind::ImporterUnavailable,
                "project importer catalog lock is poisoned; reload importers before retrying",
            ),
        }
    }

    fn make_unavailable(&self, failure: ImportFailure) {
        let mut coordinator = self.recover_pipeline_for_reload();
        let mut state = self.recover_catalog_for_reload();
        *state = CatalogState::Unavailable(failure);
        *coordinator = None;
        drop(state);
        drop(coordinator);
        self.inner.pipeline.clear_poison();
        self.inner.catalog.clear_poison();
    }

    fn catalog_failure(
        &self,
        kind: ImportFailureKind,
        error: impl std::fmt::Display,
    ) -> ImportFailure {
        project_failure(
            &self.inner.project_root,
            &self.inner.target,
            ImportFailurePhase::Preparation,
            kind,
            error,
        )
    }

    fn publication_failure(
        &self,
        kind: ImportFailureKind,
        error: impl std::fmt::Display,
    ) -> ImportFailure {
        project_failure(
            &self.inner.project_root,
            &self.inner.target,
            ImportFailurePhase::Publication,
            kind,
            error,
        )
    }

    fn lock_pipeline(&self) -> Result<MutexGuard<'_, Option<ImportPipeline>>, ImportFailure> {
        self.inner.pipeline.lock().map_err(|_| {
            self.catalog_failure(
                ImportFailureKind::ImporterUnavailable,
                "project import coordinator lock is poisoned; reload importers before retrying",
            )
        })
    }

    fn recover_pipeline_for_reload(&self) -> MutexGuard<'_, Option<ImportPipeline>> {
        self.inner
            .pipeline
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn recover_catalog_for_reload(&self) -> std::sync::RwLockWriteGuard<'_, CatalogState> {
        self.inner
            .catalog
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn dependency_index_from_manifest(
    manifest: &acacia_asset::ImportManifest,
) -> BTreeMap<String, Vec<String>> {
    PublishedImportGraph::from_manifest(manifest).dependency_index()
}

impl acacia_ecs::Resource for ProjectImportService {}

pub struct ProjectGenerationActivation<'a> {
    _reload: MutexGuard<'a, ()>,
    _pipeline: MutexGuard<'a, Option<ImportPipeline>>,
    write: Option<acacia_asset::ProjectImportWrite>,
    candidate: ProjectImportStore,
    catalog: ImporterCatalog,
    expected_generation_sha256: Sha256Digest,
    generation_sha256: Sha256Digest,
    project_root: PathBuf,
    target: ImportTarget,
}

impl ProjectGenerationActivation<'_> {
    pub fn head_path(&self) -> PathBuf {
        self.candidate.head_path()
    }

    pub fn commit(mut self) -> Result<Sha256Digest, ImportFailure> {
        let write = self
            .write
            .take()
            .expect("a prepared generation activation retains its writer lease");
        let snapshot = write
            .activate_generation(
                &self.expected_generation_sha256,
                &self.generation_sha256,
                &self.catalog,
            )
            .map_err(|error| {
                project_failure(
                    &self.project_root,
                    &self.target,
                    ImportFailurePhase::Publication,
                    ImportFailureKind::StoreRejected,
                    error,
                )
            })?;
        Ok(snapshot
            .generation_sha256()
            .cloned()
            .expect("an activated project import store has an exact generation"))
    }
}

#[cfg(all(test, feature = "import-worker-fixtures"))]
#[path = "tests/project_service/mod.rs"]
mod tests;
