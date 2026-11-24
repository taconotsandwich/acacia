#[cfg(all(feature = "acacia-graph", any(test, feature = "import-worker")))]
mod acaciadata_graph;
#[cfg(any(test, feature = "import-worker"))]
mod acaciadata_importer;
pub(crate) mod action_cache;
#[cfg(all(feature = "acacia-audio", any(test, feature = "import-worker")))]
mod audio_importer;
#[cfg(any(test, feature = "import-worker"))]
mod copy_importer;
mod evaluation;
#[cfg(all(feature = "acacia-import-fbx", any(test, feature = "import-worker")))]
mod fbx_importer;
#[cfg(all(feature = "acacia-import-gltf", any(test, feature = "import-worker")))]
mod gltf_importer;
#[cfg(all(feature = "acacia-rendering", any(test, feature = "import-worker")))]
mod image_import_settings;
#[cfg(all(feature = "acacia-rendering", any(test, feature = "import-worker")))]
mod image_importer;
#[cfg(all(test, feature = "import-worker-fixtures"))]
#[path = "tests/integration_tests/mod.rs"]
mod integration_tests;
#[cfg(any(test, feature = "import-worker"))]
mod managed_importer;
#[cfg(all(feature = "acacia-rendering3d", any(test, feature = "import-worker")))]
mod mesh_importer;
mod morph_bindings;
#[cfg(any(test, feature = "import-worker"))]
mod node_importer;
#[cfg(all(feature = "acacia-import-obj", any(test, feature = "import-worker")))]
mod obj_importer;
mod pipeline;
pub mod plugin;
mod project_catalog;
mod project_service;
mod registry;
pub mod rename_detect;
#[cfg(all(feature = "acacia-rendering", any(test, feature = "import-worker")))]
mod shader_importer;
#[cfg(all(feature = "acacia-rendering2d", any(test, feature = "import-worker")))]
mod sprite_atlas_importer;
#[cfg(all(feature = "acacia-rendering2d", any(test, feature = "import-worker")))]
mod sprite_sheet_importer;
pub mod systems;
#[cfg(all(feature = "acacia-terrain3d", any(test, feature = "import-worker")))]
mod terrain_data_importer;
#[cfg(all(test, feature = "import-worker-fixtures"))]
#[path = "tests/test_support/mod.rs"]
pub(crate) mod test_support;
#[cfg(all(feature = "acacia-ui", any(test, feature = "import-worker")))]
mod ui_document_importer;
#[cfg(all(feature = "acacia-ui", any(test, feature = "import-worker")))]
mod vector_image_importer;
#[cfg(all(feature = "acacia-video", any(test, feature = "import-worker")))]
pub mod video_import_settings;
#[cfg(all(feature = "acacia-video", any(test, feature = "import-worker")))]
mod video_importer;
#[cfg(all(feature = "acacia-video", any(test, feature = "import-worker")))]
pub mod video_limits;
#[cfg(feature = "acacia-video")]
mod video_work;
pub mod watcher;
mod worker;

#[cfg(feature = "import-worker-fixtures")]
pub use worker::{WorkerPoolConfig, WorkerPoolConfigError};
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

pub use acacia_asset::ImporterCatalogError;
pub use acacia_asset::ImporterMetadata;
pub use acacia_import_protocol::{
    ImportFailure, ImportFailureContext, ImportFailureContractError, ImportFailureKind,
    ImportFailurePhase, ManagedImporterAssembly, ManagedImporterRuntime,
};
#[cfg(all(
    any(feature = "acacia-animation3d", feature = "acacia-rendering2d"),
    test,
    feature = "import-worker-fixtures"
))]
pub(crate) use acaciadata_importer::AcaciaDataImporter;
#[cfg(all(test, feature = "import-worker-fixtures"))]
pub(crate) use copy_importer::CopyImporter;
pub use evaluation::{ImportEvaluation, ImportEvaluationStatus};
pub use pipeline::{
    ArtifactChange, ArtifactChangeKind, ImportBatchAction, ImportBatchActionCompletion,
    ImportBatchCancellation, ImportBatchCompletion, ImportBatchProgress, ImportOptions,
    ImportOutcome, RegistryValidationMode,
};
pub use plugin::AssetWatcherPlugin;
pub use project_catalog::HostPluginRole;
pub use project_service::{
    ImportPreparationControl, ProjectGenerationActivation, ProjectImportService,
    ProjectImportTransaction,
};
pub use systems::poll_watcher_system;
pub use watcher::{AssetWatcher, WatchBatch, watch_notify};
