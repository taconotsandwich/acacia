#[cfg(any(test, feature = "import-worker"))]
mod acaciadata_importer;
pub(crate) mod action_cache;
mod authoring_registry;
mod evaluation;
#[cfg(any(test, feature = "import-worker"))]
mod managed_importer;
mod managed_importer_pin;
mod morph_bindings;
#[cfg(any(test, feature = "import-worker"))]
mod node_importer;
mod pipeline;
pub mod plugin;
mod project_catalog;
mod project_service;
mod registry;
mod source_hashes;
pub mod systems;
#[cfg(test)]
#[path = "tests/test_dir.rs"]
pub(crate) mod test_dir;
#[cfg(all(test, feature = "import-worker-fixtures"))]
#[path = "tests/test_support/mod.rs"]
pub(crate) mod test_support;
pub mod watcher;
mod worker;

#[cfg(feature = "import-worker-fixtures")]
pub use registry::ImporterRegistry;
#[cfg(feature = "import-worker-fixtures")]
pub use worker::{WorkerPoolConfig, WorkerPoolConfigError, WorkerStartupError};
#[cfg(feature = "import-worker")]
pub use worker::{WorkerProcessError, run_stdio as run_import_worker_stdio};

#[cfg(feature = "import-worker-fixtures")]
pub fn start_project_import_service_fixture(
    project_root: impl AsRef<std::path::Path>,
    executable: &std::path::Path,
    initialization: &acacia_import_protocol::WorkerInitialization,
    config: WorkerPoolConfig,
) -> Result<ProjectImportService, ImportFailure> {
    ProjectImportService::fixture(project_root, executable, initialization, config)
}

#[cfg(feature = "import-worker-fixtures")]
pub fn start_importer_registry_fixture(
    executable: &std::path::Path,
    initialization: &acacia_import_protocol::WorkerInitialization,
) -> Result<ImporterRegistry, WorkerStartupError> {
    start_importer_registry_fixture_with_config(executable, initialization, WorkerPoolConfig::default())
}

#[cfg(feature = "import-worker-fixtures")]
pub fn start_importer_registry_fixture_with_config(
    executable: &std::path::Path,
    initialization: &acacia_import_protocol::WorkerInitialization,
    config: WorkerPoolConfig,
) -> Result<ImporterRegistry, WorkerStartupError> {
    ImporterRegistry::start_worker_with_config(executable, initialization, config, ImportPreparationControl::default())
}

/// The catalog type name of a timeline asset: the `type` header of the
/// `.acaciadata` document the timeline importer bakes.
pub const TIMELINE_ASSET_TYPE: &str = "acacia.timeline.timeline";

pub use acacia_asset::ImporterCatalogError;
pub use acacia_asset::ImporterMetadata;
pub use acacia_import_protocol::{
    ImportFailure, ImportFailureContext, ImportFailureContractError, ImportFailureKind, ImportFailurePhase,
    ManagedImporterAssembly, ManagedImporterRuntime,
};
#[cfg(all(test, feature = "import-worker-fixtures"))]
pub(crate) use acaciadata_importer::AcaciaDataImporter;
pub use action_cache::ActionCacheStats;
pub use authoring_registry::{AuthoringComponents, OutsideComponent, OutsideRole, authoring_components};
pub use evaluation::{ImportEvaluation, ImportEvaluationStatus};
pub use managed_importer_pin::{ManagedImporterPinError, pin_managed_importers};
pub use pipeline::{
    ArtifactChange, ArtifactChangeKind, CompiledAssetDiagnostic, ImportActionTiming, ImportBatchAction,
    ImportBatchActionCompletion, ImportBatchCancellation, ImportBatchCompletion, ImportBatchProgress, ImportOptions,
    ImportOutcome, ImportReport, ProjectMaterialCompileReport, RegistryValidationMode, RetriedImport,
    root_compiled_asset_diagnostics,
};
#[cfg(feature = "shader-compiler")]
pub use pipeline::{ProjectMaterialInputs, collect_project_material_inputs};
pub use plugin::AssetWatcherPlugin;
pub use project_service::{
    EditorTargetHeal, EditorTargetImportReason, EditorTargetPreparationProgress, FailedLoadRetry,
    ImportPreparationControl, ProjectGenerationActivation, ProjectImportService, ProjectImportTransaction,
};
pub use systems::poll_watcher_system;
pub use watcher::{AssetWatcher, WatchBatch, watch_notify};
pub use worker::compiled_graph_domains;
