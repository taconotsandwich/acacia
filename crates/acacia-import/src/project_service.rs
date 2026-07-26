use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

use acacia_asset::{
    AssetRegistry, ImportTarget, ImporterCatalog, ImporterSettings, ProjectImportStore,
    Sha256Digest,
};
use acacia_core::AssetId;
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use crate::action_cache::ActionCacheTransport;
use crate::pipeline::failure::project_failure;
use crate::pipeline::{
    ImportBatchCancellation, ImportBatchCompletion, ImportBatchProgress, ImportOptions,
    ImportOutcome, ImportPipeline, PublishedImportGraph,
};
#[cfg(feature = "import-worker-fixtures")]
use crate::project_catalog::project_importer_registry_with_worker;
use crate::project_catalog::{project_importer_registry, HostPluginRole};
use crate::registry::ImporterRegistry;
#[cfg(feature = "import-worker-fixtures")]
use crate::worker::WorkerPoolConfig;

#[cfg(feature = "import-worker-fixtures")]
use acacia_import_protocol::WorkerInitialization;

mod progress;
use progress::ProjectImportBatch;
mod action_cache;
use action_cache::resolve_project_action_cache;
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
    factory: ImporterRegistryFactory,
    reload: Mutex<()>,
    pipeline: Mutex<Option<ImportPipeline>>,
    catalog: RwLock<CatalogState>,
}

enum CatalogState {
    Available(ImporterCatalog),
    Unavailable(ImportFailure),
}

#[derive(Clone)]
enum ImporterRegistryFactory {
    Project,
    #[cfg(feature = "import-worker-fixtures")]
    ProjectWithWorker(PathBuf),
    #[cfg(feature = "import-worker-fixtures")]
    Fixture {
        executable: PathBuf,
        initialization: WorkerInitialization,
        config: WorkerPoolConfig,
    },
}

impl ProjectImportService {
    pub fn open(
        project_root: impl AsRef<Path>,
        role: HostPluginRole,
        target: &ImportTarget,
    ) -> Result<Self, ImportFailure> {
        Self::build(
            project_root.as_ref(),
            role,
            target.clone(),
            ImporterRegistryFactory::Project,
        )
    }

    #[cfg(feature = "import-worker-fixtures")]
    pub fn open_with_worker(
        project_root: impl AsRef<Path>,
        role: HostPluginRole,
        target: &ImportTarget,
        executable: &Path,
    ) -> Result<Self, ImportFailure> {
        Self::build(
            project_root.as_ref(),
            role,
            target.clone(),
            ImporterRegistryFactory::ProjectWithWorker(executable.to_path_buf()),
        )
    }

    #[cfg(feature = "import-worker-fixtures")]
    pub(crate) fn fixture(
        project_root: impl AsRef<Path>,
        executable: &Path,
        initialization: &WorkerInitialization,
        config: WorkerPoolConfig,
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
        )
    }

    fn build(
        project_root: &Path,
        role: HostPluginRole,
        target: ImportTarget,
        factory: ImporterRegistryFactory,
    ) -> Result<Self, ImportFailure> {
        let project_root = canonical_project_root(project_root, &target)?;
        let action_cache = factory.action_cache(&project_root, &target)?;
        let registry = factory.create(&project_root, role, &target)?;
        let catalog = registry.catalog().clone();
        let pipeline =
            ImportPipeline::with_importer_registry(&project_root, registry, action_cache);
        Ok(Self {
            inner: Arc::new(ProjectImportServiceInner {
                asset_dir: project_root.join("assets"),
                project_root,
                target,
                role,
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

    pub fn validate_registry(&self, registry: &AssetRegistry) -> Result<(), ImportFailure> {
        self.available_catalog()?
            .validate_registry(registry)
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
        let candidate =
            ProjectImportStore::open_generation(&self.inner.project_root, generation_sha256)
                .map_err(|error| {
                    self.publication_failure(ImportFailureKind::StoreRejected, error)
                })?;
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
        if let Err(error) = registry.validate_registry(store.registry()) {
            let failure = self.catalog_failure(ImportFailureKind::StoreRejected, error);
            drop(store);
            self.make_unavailable(failure.clone());
            return Err(failure);
        }
        drop(store);
        let catalog = registry.catalog().clone();
        let pipeline = ImportPipeline::with_importer_registry(
            &self.inner.project_root,
            registry,
            action_cache,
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

impl ImporterRegistryFactory {
    fn action_cache(
        &self,
        project_root: &Path,
        target: &ImportTarget,
    ) -> Result<Option<Arc<dyn ActionCacheTransport>>, ImportFailure> {
        match self {
            Self::Project => resolve_project_action_cache(project_root, target),
            #[cfg(feature = "import-worker-fixtures")]
            Self::ProjectWithWorker(_) => resolve_project_action_cache(project_root, target),
            #[cfg(feature = "import-worker-fixtures")]
            Self::Fixture { .. } => Ok(None),
        }
    }

    fn create(
        &self,
        project_root: &Path,
        role: HostPluginRole,
        target: &ImportTarget,
    ) -> Result<ImporterRegistry, ImportFailure> {
        match self {
            Self::Project => project_importer_registry(project_root, role, target),
            #[cfg(feature = "import-worker-fixtures")]
            Self::ProjectWithWorker(executable) => {
                project_importer_registry_with_worker(project_root, role, target, executable)
            }
            #[cfg(feature = "import-worker-fixtures")]
            Self::Fixture {
                executable,
                initialization,
                config,
            } => ImporterRegistry::start_worker_with_config(executable, initialization, *config)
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

fn canonical_project_root(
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

#[cfg(all(test, feature = "import-worker-fixtures"))]
mod tests;
