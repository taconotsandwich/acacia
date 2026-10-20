use std::path::{Path, PathBuf};

use acacia_asset::{
    normalize_importer_extension, AssetRegistry, AssetRegistryError, ImportActionIdentity,
    ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportManifest, ImportProgressSink,
    ImportResult, ImportTarget, ImporterCatalog, ImporterCatalogEntry, ImporterRequest,
    ImporterResponse, ImporterSettings, RegistryEntry,
};
use acacia_core::AssetId;
use acacia_import_protocol::{
    ImportFailure, ImportFailureContext, ImportFailureKind, ImportFailurePhase,
    WorkerInitialization,
};

use crate::worker::{WorkerPoolConfig, WorkerStartupError, WorkerSupervisor};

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
    catalog: ImporterCatalog,
    worker: WorkerSupervisor,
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
        Self::start_worker_with_config(
            executable,
            initialization,
            WorkerPoolConfig::default(),
            control,
        )
    }

    pub(crate) fn start_worker_with_config(
        executable: &Path,
        initialization: &WorkerInitialization,
        config: WorkerPoolConfig,
        control: crate::ImportPreparationControl,
    ) -> Result<Self, WorkerStartupError> {
        let (worker, catalog) =
            WorkerSupervisor::start(executable, initialization, config, control)?;
        Ok(Self {
            target: initialization.target().clone(),
            catalog,
            worker,
        })
    }

    #[cfg(all(
        test,
        feature = "import-worker-fixtures",
        feature = "acacia-animation2d",
        feature = "acacia-animation3d"
    ))]
    pub(crate) fn resolve(
        &self,
        path: &Path,
    ) -> Result<&ImporterCatalogEntry, ImporterResolutionError> {
        self.catalog_entry_for_source(path)
    }

    pub(crate) fn catalog_entry_for_source(
        &self,
        path: &Path,
    ) -> Result<&ImporterCatalogEntry, ImporterResolutionError> {
        let extension =
            path.extension()
                .ok_or_else(|| ImporterResolutionError::MissingExtension {
                    path: path.to_path_buf(),
                })?;
        let extension =
            extension
                .to_str()
                .ok_or_else(|| ImporterResolutionError::NonUtf8Extension {
                    path: path.to_path_buf(),
                })?;
        self.catalog_entry_for_extension(extension)
    }

    fn catalog_entry_for_extension(
        &self,
        extension: &str,
    ) -> Result<&ImporterCatalogEntry, ImporterResolutionError> {
        let normalized = normalize_importer_extension(extension).ok_or_else(|| {
            ImporterResolutionError::MalformedExtension {
                extension: extension.to_string(),
            }
        })?;
        self.catalog
            .importers()
            .iter()
            .find(|entry| entry.metadata().extensions.contains(&normalized))
            .ok_or(ImporterResolutionError::UnknownExtension {
                extension: normalized,
            })
    }

    #[cfg(all(
        test,
        feature = "import-worker-fixtures",
        feature = "acacia-animation2d",
        feature = "acacia-animation3d"
    ))]
    pub(crate) fn resolve_by_id(
        &self,
        id: &str,
    ) -> Result<&ImporterCatalogEntry, ImporterResolutionError> {
        self.catalog_entry_by_id(id)
    }

    pub fn catalog_entry_by_id(
        &self,
        id: &str,
    ) -> Result<&ImporterCatalogEntry, ImporterResolutionError> {
        self.catalog
            .importers()
            .iter()
            .find(|entry| entry.metadata().id == id)
            .ok_or_else(|| ImporterResolutionError::UnknownImporterId { id: id.to_string() })
    }

    pub fn analyze(
        &self,
        importer_id: &str,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, ImportFailure> {
        match self.worker.invoke(
            importer_id,
            ImporterRequest::Analyze(request.clone()),
            &mut (),
        )? {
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
        match self.worker.invoke(
            importer_id,
            ImporterRequest::Execute(request.clone()),
            progress,
        )? {
            ImporterResponse::Executed(result) => Ok(result),
            _ => unreachable!("worker client validates importer response operations"),
        }
    }

    pub(crate) fn worker_capacity(&self) -> usize {
        self.worker.capacity()
    }

    pub fn validate_registry(&self, registry: &AssetRegistry) -> Result<(), AssetRegistryError> {
        self.catalog.validate_registry(registry)
    }

    pub fn materialize_registry_defaults(
        &self,
        registry: &mut AssetRegistry,
    ) -> Result<usize, AssetRegistryError> {
        self.catalog.materialize_registry_defaults(registry)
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
        self.catalog
            .replace_registry_importer_settings(registry, id, settings)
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
        let entry = self.catalog_entry_by_id(importer_id).map_err(|error| {
            analysis_failure(
                request,
                importer_id,
                ImportFailureKind::ImporterUnavailable,
                error,
            )
        })?;
        crate::pipeline::validate_action_request(request).map_err(|error| {
            analysis_failure(
                request,
                importer_id,
                ImportFailureKind::InvalidAction,
                error,
            )
        })?;
        entry
            .settings_schema()
            .validate(request.settings())
            .map_err(|error| {
                analysis_failure(
                    request,
                    importer_id,
                    ImportFailureKind::InvalidAction,
                    error,
                )
            })?;
        let analysis = self.analyze(importer_id, request)?;
        analysis.validate_for(request).map_err(|error| {
            analysis_failure(
                request,
                importer_id,
                ImportFailureKind::InvalidAction,
                error,
            )
        })?;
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
        let entry = self.catalog_entry_by_id(importer_id).map_err(|error| {
            analysis_failure(
                request,
                importer_id,
                ImportFailureKind::ImporterUnavailable,
                error,
            )
        })?;
        let validated = crate::pipeline::validate_action_request(request).map_err(|error| {
            analysis_failure(
                request,
                importer_id,
                ImportFailureKind::InvalidAction,
                error,
            )
        })?;
        entry
            .settings_schema()
            .validate(request.settings())
            .map_err(|error| {
                analysis_failure(
                    request,
                    importer_id,
                    ImportFailureKind::InvalidAction,
                    error,
                )
            })?;
        analysis.validate_for(request).map_err(|error| {
            analysis_failure(
                request,
                importer_id,
                ImportFailureKind::InvalidAction,
                error,
            )
        })?;
        crate::pipeline::materialize_import_action(request, analysis, entry, manifest, validated)
            .map_err(|error| {
                analysis_failure(
                    request,
                    importer_id,
                    ImportFailureKind::InvalidAction,
                    error,
                )
            })
    }

    pub fn register_imported_source(
        &self,
        registry: &mut AssetRegistry,
        path: &str,
        type_name: impl Into<String>,
    ) -> Result<AssetId, AssetRegistryError> {
        self.catalog
            .register_imported_source(registry, path, type_name)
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
