use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use acacia_asset::{
    AssetRegistry, AssetRegistryError, DroppedAssetImporterSetting, ImportActionIdentity, ImportAnalysis,
    ImportAnalyzeRequest, ImportExecuteRequest, ImportManifest, ImportProgressSink, ImportResult, ImportTarget,
    ImporterCatalog, ImporterCatalogEntry, ImporterRequest, ImporterResponse, ImporterSettings, RegistryEntry,
    normalize_importer_extension,
};
use acacia_core::AssetId;
use acacia_import_protocol::{
    ImportFailure, ImportFailureContext, ImportFailureKind, ImportFailurePhase, WorkerInitialization,
};

use crate::source_hashes::SourceHashes;
use crate::worker::{WorkerPoolConfig, WorkerStartupError, WorkerSupervisor, worker_request_hooks};

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ImporterResolutionError {
    #[error("source `{path}` has no file extension")]
    MissingExtension { path: PathBuf },
    #[error("source `{path}` has a non-UTF-8 file extension")]
    NonUtf8Extension { path: PathBuf },
    #[error("file extension `{extension}` is malformed")]
    MalformedExtension { extension: String },
    #[error("no importer owns file extension `{extension}`")]
    UnknownExtension { extension: String },
    #[error("no importer is registered with id `{id}`")]
    UnknownImporterId { id: String },
}

pub struct ImporterRegistry {
    target: ImportTarget,
    engine_packages: Vec<String>,
    catalog: ImporterCatalog,
    worker: WorkerSupervisor,
    warned_dropped_settings: Mutex<HashSet<(String, String, String)>>,
    source_hashes: Arc<SourceHashes>,
}

impl ImporterRegistry {
    pub(crate) fn shutdown(&self) -> Result<(), acacia_process_supervisor::ProcessRunError> {
        self.worker.shutdown()
    }

    pub(crate) fn start_worker(
        executable: &Path,
        initialization: &WorkerInitialization,
        control: crate::ImportPreparationControl,
    ) -> Result<Self, WorkerStartupError> {
        Self::start_worker_with_config(executable, initialization, WorkerPoolConfig::default(), control)
    }

    pub(crate) fn start_worker_with_config(
        executable: &Path,
        initialization: &WorkerInitialization,
        config: WorkerPoolConfig,
        control: crate::ImportPreparationControl,
    ) -> Result<Self, WorkerStartupError> {
        let hooks = worker_request_hooks(initialization);
        let (worker, catalog) = WorkerSupervisor::start(executable, initialization, config, hooks, control)?;
        Ok(Self {
            target: initialization.target().clone(),
            engine_packages: initialization.engine_packages().to_vec(),
            catalog,
            worker,
            warned_dropped_settings: Mutex::new(HashSet::new()),
            source_hashes: Arc::default(),
        })
    }

    pub(crate) fn catalog_entry_for_source(
        &self,
        path: &Path,
    ) -> Result<&ImporterCatalogEntry, ImporterResolutionError> {
        let extension = path
            .extension()
            .ok_or_else(|| ImporterResolutionError::MissingExtension {
                path: path.to_path_buf(),
            })?;
        let extension = extension
            .to_str()
            .ok_or_else(|| ImporterResolutionError::NonUtf8Extension {
                path: path.to_path_buf(),
            })?;
        let normalized =
            normalize_importer_extension(extension).ok_or_else(|| ImporterResolutionError::MalformedExtension {
                extension: extension.to_string(),
            })?;
        self.catalog
            .entry_for_source(path)
            .ok_or(ImporterResolutionError::UnknownExtension { extension: normalized })
    }

    pub fn catalog_entry_by_id(&self, id: &str) -> Result<&ImporterCatalogEntry, ImporterResolutionError> {
        self.catalog
            .importers()
            .iter()
            .find(|entry| entry.metadata().id == id)
            .ok_or_else(|| ImporterResolutionError::UnknownImporterId { id: id.to_string() })
    }

    pub fn analyze(&self, importer_id: &str, request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, ImportFailure> {
        let _span = tracing::info_span!(target: "acacia::import", "importer_analyze", importer = importer_id).entered();
        match self
            .worker
            .invoke(importer_id, ImporterRequest::Analyze(request.clone()), &mut ())?
        {
            ImporterResponse::Analyzed(analysis) => Ok(analysis),
            _ => unreachable!("worker client validates importer response operations"),
        }
    }

    pub fn execute(
        &self,
        importer_id: &str,
        request: &ImportExecuteRequest,
        progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, ImportFailure> {
        let _span = tracing::info_span!(
            target: "acacia::import",
            "importer_dispatch",
            importer = importer_id,
        )
        .entered();
        match self
            .worker
            .invoke(importer_id, ImporterRequest::Execute(request.clone()), progress)?
        {
            ImporterResponse::Executed(result) => Ok(result),
            _ => unreachable!("worker client validates importer response operations"),
        }
    }

    pub(crate) fn worker_capacity(&self) -> usize {
        self.worker.capacity()
    }

    pub(crate) fn worker_spawn_count(&self) -> u64 {
        self.worker.spawn_count()
    }

    pub fn materialize_registry_defaults(&self, registry: &mut AssetRegistry) -> Result<usize, AssetRegistryError> {
        let (count, dropped) = self.catalog.materialize_registry_defaults_reporting(registry)?;
        self.warn_dropped_settings(&dropped);
        Ok(count)
    }

    pub(crate) fn effective_entry_settings(
        &self,
        entry: &RegistryEntry,
    ) -> Result<Option<ImporterSettings>, AssetRegistryError> {
        let Some(binding) = entry.importer() else {
            return Ok(None);
        };
        let Some(owner) = self.catalog.entry_for_source(Path::new(entry.path())) else {
            return Ok(Some(binding.settings().clone()));
        };
        if owner.metadata().id != binding.importer_id() {
            return Ok(Some(binding.settings().clone()));
        }
        let reconciled = owner.reconcile_settings(binding.settings()).map_err(|error| {
            AssetRegistryError::Import(format!(
                "asset '{}' has invalid settings for importer '{}': {error}",
                entry.path(),
                binding.importer_id()
            ))
        })?;
        let dropped: Vec<DroppedAssetImporterSetting> = reconciled
            .dropped
            .into_iter()
            .map(|item| DroppedAssetImporterSetting {
                asset_path: entry.path().to_owned(),
                importer_id: binding.importer_id().to_owned(),
                field: item.field,
                reason: item.reason,
            })
            .collect();
        self.warn_dropped_settings(&dropped);
        Ok(Some(reconciled.settings))
    }

    fn warn_dropped_settings(&self, dropped: &[DroppedAssetImporterSetting]) {
        if dropped.is_empty() {
            return;
        }
        let mut warned = self
            .warned_dropped_settings
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        for item in dropped {
            let key = (item.asset_path.clone(), item.importer_id.clone(), item.field.clone());
            if warned.insert(key) {
                tracing::warn!(
                    target: "acacia::import",
                    asset = %item.asset_path,
                    importer = %item.importer_id,
                    field = %item.field,
                    "dropped stored setting '{}' on '{}' for importer '{}' ({}); using default",
                    item.field,
                    item.asset_path,
                    item.importer_id,
                    item.reason
                );
            }
        }
    }

    pub fn validate_registry_entry(&self, entry: &RegistryEntry) -> Result<(), AssetRegistryError> {
        self.catalog.validate_registry_entry(entry)
    }

    pub fn replace_importer_settings(
        &self,
        registry: &mut AssetRegistry,
        id: AssetId,
        settings: ImporterSettings,
    ) -> Result<(), AssetRegistryError> {
        self.catalog.replace_registry_importer_settings(registry, id, settings)
    }

    pub fn materialize_action(
        &self,
        importer_id: &str,
        request: &ImportAnalyzeRequest,
        manifest: &ImportManifest,
    ) -> Result<ImportActionIdentity, ImportFailure> {
        validate_manifest_target(importer_id, request, manifest)?;
        let analysis = self.analyze_action(importer_id, request)?;
        self.materialize_analyzed_action(importer_id, request, &analysis, manifest)
    }

    pub(crate) fn analyze_action(
        &self,
        importer_id: &str,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, ImportFailure> {
        let entry = self
            .catalog_entry_by_id(importer_id)
            .map_err(|error| analysis_failure(request, importer_id, ImportFailureKind::ImporterUnavailable, error))?;
        crate::pipeline::validate_action_request(request)
            .map_err(|error| analysis_failure(request, importer_id, ImportFailureKind::InvalidAction, error))?;
        entry
            .settings_schema()
            .validate(request.settings())
            .map_err(|error| analysis_failure(request, importer_id, ImportFailureKind::InvalidAction, error))?;
        let analysis = self.analyze(importer_id, request)?;
        analysis
            .validate_for(request)
            .map_err(|error| analysis_failure(request, importer_id, ImportFailureKind::InvalidAction, error))?;
        Ok(analysis)
    }

    pub(crate) fn materialize_analyzed_action(
        &self,
        importer_id: &str,
        request: &ImportAnalyzeRequest,
        analysis: &ImportAnalysis,
        manifest: &ImportManifest,
    ) -> Result<ImportActionIdentity, ImportFailure> {
        validate_manifest_target(importer_id, request, manifest)?;
        let entry = self
            .catalog_entry_by_id(importer_id)
            .map_err(|error| analysis_failure(request, importer_id, ImportFailureKind::ImporterUnavailable, error))?;
        let validated = crate::pipeline::validate_action_request(request)
            .map_err(|error| analysis_failure(request, importer_id, ImportFailureKind::InvalidAction, error))?;
        entry
            .settings_schema()
            .validate(request.settings())
            .map_err(|error| analysis_failure(request, importer_id, ImportFailureKind::InvalidAction, error))?;
        analysis
            .validate_for(request)
            .map_err(|error| analysis_failure(request, importer_id, ImportFailureKind::InvalidAction, error))?;
        crate::pipeline::materialize_import_action(request, analysis, entry, manifest, validated, &self.source_hashes)
            .map_err(|error| analysis_failure(request, importer_id, ImportFailureKind::InvalidAction, error))
    }

    pub fn register_imported_source(
        &self,
        registry: &mut AssetRegistry,
        path: &str,
        type_name: impl Into<String>,
    ) -> Result<AssetId, AssetRegistryError> {
        self.catalog.register_imported_source(registry, path, type_name)
    }

    pub fn has_importer_for_file(&self, path: &Path) -> bool {
        self.catalog_entry_for_source(path).is_ok()
    }

    pub fn catalog(&self) -> &ImporterCatalog {
        &self.catalog
    }

    pub fn target(&self) -> &ImportTarget {
        &self.target
    }

    pub(crate) fn source_hashes(&self) -> &Arc<SourceHashes> {
        &self.source_hashes
    }

    pub(crate) fn engine_packages(&self) -> &[String] {
        &self.engine_packages
    }
}

fn validate_manifest_target(
    importer_id: &str,
    request: &ImportAnalyzeRequest,
    manifest: &ImportManifest,
) -> Result<(), ImportFailure> {
    if manifest.target() == request.target() {
        return Ok(());
    }
    Err(analysis_failure(
        request,
        importer_id,
        ImportFailureKind::InvalidAction,
        format!(
            "import action target `{}` does not match manifest target `{}`",
            target_label(request.target()),
            target_label(manifest.target())
        ),
    ))
}

fn analysis_failure(
    request: &ImportAnalyzeRequest,
    importer_id: &str,
    kind: ImportFailureKind,
    error: impl std::fmt::Display,
) -> ImportFailure {
    ImportFailure::new(
        ImportFailurePhase::Analysis,
        kind,
        request.target().clone(),
        ImportFailureContext::Source {
            source_path: request.source_path().to_string(),
            source_key: Some(request.source_key().clone()),
            asset_id: Some(request.asset_id()),
            importer_id: Some(importer_id.to_string()),
        },
        error.to_string(),
    )
    .expect("validated analysis request must form a structured import failure")
}

fn target_label(target: &ImportTarget) -> String {
    serde_json::to_string(target).expect("import target must serialize")
}
