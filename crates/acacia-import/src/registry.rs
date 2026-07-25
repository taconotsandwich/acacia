use std::path::{Path, PathBuf};

use acacia_asset::{
    normalize_importer_extension, AssetRegistry, AssetRegistryError, ImportActionIdentity,
    ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportManifest, ImportResult,
    ImportTarget, ImportValidateSettingsRequest, ImporterBinding, ImporterCatalog,
    ImporterCatalogEntry, ImporterRequest, ImporterResponse, ImporterSettings, RegistryEntry,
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
    engine_identity: String,
    target: ImportTarget,
    catalog: ImporterCatalog,
    worker: WorkerSupervisor,
}

impl ImporterRegistry {
    pub(crate) fn start_worker(
        executable: &Path,
        initialization: &WorkerInitialization,
    ) -> Result<Self, WorkerStartupError> {
        Self::start_worker_with_config(executable, initialization, WorkerPoolConfig::default())
    }

    pub(crate) fn start_worker_with_config(
        executable: &Path,
        initialization: &WorkerInitialization,
        config: WorkerPoolConfig,
    ) -> Result<Self, WorkerStartupError> {
        let (worker, catalog) = WorkerSupervisor::start(executable, initialization, config)?;
        Ok(Self {
            engine_identity: initialization.engine_identity().to_string(),
            target: initialization.target().clone(),
            catalog,
            worker,
        })
    }

    pub fn resolve(&self, path: &Path) -> Result<&ImporterCatalogEntry, ImporterResolutionError> {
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

    pub fn resolve_extension(
        &self,
        extension: &str,
    ) -> Result<&ImporterCatalogEntry, ImporterResolutionError> {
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

    pub fn resolve_by_id(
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

    pub fn validate_settings(
        &self,
        importer_id: &str,
        request: &ImportValidateSettingsRequest,
    ) -> Result<(), ImportFailure> {
        match self.worker.invoke(
            importer_id,
            ImporterRequest::ValidateSettings(request.clone()),
        )? {
            ImporterResponse::SettingsValidated => Ok(()),
            _ => unreachable!("worker client validates importer response operations"),
        }
    }

    pub fn analyze(
        &self,
        importer_id: &str,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, ImportFailure> {
        match self
            .worker
            .invoke(importer_id, ImporterRequest::Analyze(request.clone()))?
        {
            ImporterResponse::Analyzed(analysis) => Ok(analysis),
            _ => unreachable!("worker client validates importer response operations"),
        }
    }

    pub fn execute(
        &self,
        importer_id: &str,
        request: &ImportExecuteRequest,
    ) -> Result<ImportResult, ImportFailure> {
        match self
            .worker
            .invoke(importer_id, ImporterRequest::Execute(request.clone()))?
        {
            ImporterResponse::Executed(result) => Ok(result),
            _ => unreachable!("worker client validates importer response operations"),
        }
    }

    pub(crate) fn worker_capacity(&self) -> usize {
        self.worker.capacity()
    }

    pub fn default_binding_for_source(
        &self,
        path: &Path,
    ) -> Result<ImporterBinding, AssetRegistryError> {
        self.catalog.default_binding_for_source(path)
    }

    pub fn validate_registry(&self, registry: &AssetRegistry) -> Result<(), AssetRegistryError> {
        self.catalog.validate_registry(registry)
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
        self.validate_settings(
            importer_id,
            &ImportValidateSettingsRequest {
                settings: request.settings().clone(),
            },
        )?;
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

    pub fn configure_imported_source(
        &self,
        registry: &mut AssetRegistry,
        path: &str,
        type_name: impl Into<String>,
        settings: ImporterSettings,
    ) -> Result<AssetId, AssetRegistryError> {
        self.catalog
            .configure_imported_source(registry, path, type_name, settings)
    }

    pub fn has_importer_for_file(&self, path: &Path) -> bool {
        self.catalog_entry_for_source(path).is_ok()
    }

    pub fn catalog(&self) -> &ImporterCatalog {
        &self.catalog
    }

    pub fn engine_identity(&self) -> &str {
        &self.engine_identity
    }

    pub fn target(&self) -> &ImportTarget {
        &self.target
    }

    pub fn into_pipeline(
        self,
        project_root: impl Into<PathBuf>,
    ) -> crate::pipeline::ImportPipeline {
        crate::pipeline::ImportPipeline::with_importer_registry(project_root, self)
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
