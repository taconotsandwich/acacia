use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use acacia_asset::{
    AssetRegistry, AssetRegistryError, ImportManifest, ImportTarget, ProjectImportStore, ProjectImportWrite,
    Sha256Digest,
};
use acacia_core::AssetId;

use acacia_project::manifest::ImportCacheRetry;

use crate::action_cache::{ActionCacheStats, ActionCacheTransport};
use crate::registry::ImporterRegistry;

#[path = "pipeline/action.rs"]
mod action;
#[path = "pipeline/discovery.rs"]
mod discovery;
#[path = "pipeline/execution.rs"]
mod execution;
#[path = "pipeline/failure.rs"]
pub(crate) mod failure;
#[path = "pipeline/importers.rs"]
mod importers;
#[path = "pipeline/operations.rs"]
mod operations;
#[path = "pipeline/paths.rs"]
mod paths;
mod planning;
#[path = "pipeline/progress.rs"]
mod progress;
#[path = "pipeline/project_materials/mod.rs"]
mod project_materials;
#[path = "pipeline/pruning.rs"]
mod pruning;
#[path = "pipeline/publication.rs"]
mod publication;
#[path = "pipeline/published_graph.rs"]
mod published_graph;
#[path = "pipeline/resolution.rs"]
mod resolution;
#[path = "pipeline/retry.rs"]
mod retry;
#[path = "pipeline/scheduler.rs"]
mod scheduler;
#[path = "pipeline/selection.rs"]
mod selection;
#[path = "pipeline/stale.rs"]
mod stale;
#[path = "pipeline/state.rs"]
mod state;
pub(crate) use action::{materialize_import_action, validate_action_request};
pub use progress::{
    ImportBatchAction, ImportBatchActionCompletion, ImportBatchCancellation, ImportBatchCompletion, ImportBatchProgress,
};
pub(crate) use progress::{ImportBatchProgressReporter, ImportBatchRun};
pub use project_materials::{CompiledAssetDiagnostic, ProjectMaterialCompileReport, root_compiled_asset_diagnostics};
#[cfg(feature = "shader-compiler")]
pub use project_materials::{ProjectMaterialInputs, collect_project_material_inputs};
pub(crate) use project_materials::{Stage2PublishResult, merge_stage2_outcomes, merge_stage2_single_outcome};
pub(crate) use published_graph::{PublishedImportGraph, current_source_key};
pub use retry::RetriedImport;

pub(crate) struct ImportPipeline {
    registry: AssetRegistry,
    manifest: ImportManifest,
    importer_registry: Arc<ImporterRegistry>,
    project_root: PathBuf,
    asset_dir: PathBuf,
    target: ImportTarget,
    action_cache: Option<Arc<dyn ActionCacheTransport>>,
    cache_retry: ImportCacheRetry,
    registry_validation_mode: RegistryValidationMode,
    write: Option<ProjectImportWrite>,
    snapshot: Option<ProjectImportStore>,
    reported_worker_spawns: u64,
    active_batch: ImportBatchMetrics,
    last_report: ImportReport,
    last_stage2: Option<Stage2PublishResult>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ImportBatchMetrics {
    pub(crate) started: Option<Instant>,
    pub(crate) planning_ms: f64,
    pub(crate) publish_ns: u64,
    pub(crate) cache_before: ActionCacheStats,
}

impl ImportBatchMetrics {
    pub(crate) fn reset(&mut self, cache: Option<&dyn ActionCacheTransport>) {
        self.started = Some(Instant::now());
        self.planning_ms = 0.0;
        self.publish_ns = 0;
        self.cache_before = cache.map(ActionCacheTransport::stats).unwrap_or_default();
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportActionTiming {
    pub source_path: String,
    pub importer_id: String,
    pub duration_ms: f64,
    pub output_bytes: u64,
    pub cache_hit: bool,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub target: String,
    pub total_ms: f64,
    pub planning_ms: f64,
    pub publish_ms: f64,
    pub executed_count: usize,
    pub skipped_count: usize,
    pub worker_spawns: u64,
    pub action_cache: ActionCacheStats,
    #[serde(default)]
    pub actions: Vec<ImportActionTiming>,
    /// The sources whose import cache entries the batch cleared and imported
    /// again, each with the failure that cleared it.
    #[serde(default)]
    pub retried: Vec<RetriedImport>,
    /// Stage 2 project shader and material compilation summary for the commit.
    #[serde(default)]
    pub project_materials: ProjectMaterialCompileReport,
    /// Root Stage 2 diagnostics newly emitted or updated during publication.
    #[serde(default)]
    pub compiled_diagnostics: Vec<CompiledAssetDiagnostic>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RegistryValidationMode {
    #[default]
    Strict,
    TolerateUnbound,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ImportOptions {
    pub force: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportOutcome {
    pub asset_id: AssetId,
    pub importer_id: String,
    pub source_path: String,
    pub executed: bool,
    pub artifacts: Vec<ArtifactChange>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ArtifactChangeKind {
    Added,
    Updated,
    Removed,
    Unchanged,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArtifactChange {
    pub kind: ArtifactChangeKind,
    pub asset_id: AssetId,
    pub subasset: Option<String>,
    pub type_name: String,
    pub output_path: PathBuf,
    pub object_sha256: Sha256Digest,
    pub dependencies: Vec<AssetId>,
}

impl ImportOutcome {
    pub fn is_skipped(&self) -> bool {
        !self.executed
    }

    pub fn changed_asset_ids(&self) -> impl Iterator<Item = AssetId> + '_ {
        self.artifacts
            .iter()
            .filter_map(|artifact| (artifact.kind != ArtifactChangeKind::Unchanged).then_some(artifact.asset_id))
    }
}

impl ImportPipeline {
    pub(crate) fn shutdown(&self) -> Result<(), acacia_process_supervisor::ProcessRunError> {
        self.importer_registry.shutdown()
    }

    #[cfg(all(test, feature = "import-worker-fixtures"))]
    pub(crate) fn worker_spawn_count(&self) -> u64 {
        self.importer_registry.worker_spawn_count()
    }

    #[cfg(all(test, feature = "import-worker-fixtures"))]
    pub(crate) fn with_importer_registry(
        project_root: impl Into<PathBuf>,
        importer_registry: ImporterRegistry,
        action_cache: Option<Arc<dyn ActionCacheTransport>>,
    ) -> Self {
        Self::with_importer_registry_and_validation_mode(
            project_root,
            importer_registry,
            action_cache,
            RegistryValidationMode::Strict,
        )
    }

    pub(crate) fn with_importer_registry_and_validation_mode(
        project_root: impl Into<PathBuf>,
        importer_registry: ImporterRegistry,
        action_cache: Option<Arc<dyn ActionCacheTransport>>,
        registry_validation_mode: RegistryValidationMode,
    ) -> Self {
        let project_root = project_root.into();
        let target = importer_registry.target().clone();
        Self {
            registry: AssetRegistry::new(),
            manifest: ImportManifest::new(target.clone()),
            importer_registry: Arc::new(importer_registry),
            asset_dir: project_root.join("assets"),
            project_root,
            target: target.clone(),
            action_cache,
            cache_retry: ImportCacheRetry::default(),
            registry_validation_mode,
            write: None,
            snapshot: None,
            reported_worker_spawns: 0,
            active_batch: ImportBatchMetrics::default(),
            last_report: ImportReport {
                target: format!("{}-{}", target.platform(), target.role().as_str()),
                ..ImportReport::default()
            },
            last_stage2: None,
        }
    }

    /// This pipeline, clearing stale import cache entries and importing their
    /// sources again as `cache_retry` says.
    pub(crate) fn with_cache_retry(mut self, cache_retry: ImportCacheRetry) -> Self {
        self.cache_retry = cache_retry;
        self
    }

    pub(crate) fn cache_retry(&self) -> ImportCacheRetry {
        self.cache_retry
    }

    pub(crate) fn last_report(&self) -> &ImportReport {
        &self.last_report
    }

    pub(crate) fn take_last_stage2(&mut self) -> Option<Stage2PublishResult> {
        self.last_stage2.take()
    }

    pub(crate) fn output_path(&self, id: AssetId) -> Result<Option<PathBuf>, AssetRegistryError> {
        if let Some(write) = &self.write {
            let Some(output) = self.manifest.published_output(id) else {
                return Ok(None);
            };
            return Ok(Some(write.object_path(&output.object_sha256)));
        }
        match &self.snapshot {
            Some(snapshot) => snapshot.output_path(&self.target, id),
            None => Ok(None),
        }
    }

    pub(crate) fn registry(&self) -> &AssetRegistry {
        &self.registry
    }

    pub(crate) fn manifest(&self) -> &ImportManifest {
        &self.manifest
    }

    pub(crate) fn base_generation_sha256(&self) -> Option<&Sha256Digest> {
        self.write.as_ref().and_then(ProjectImportWrite::base_generation_sha256)
    }

    #[cfg(all(test, feature = "import-worker-fixtures", feature = "shader-compiler"))]
    pub(crate) fn source_hashes(&self) -> &Arc<crate::source_hashes::SourceHashes> {
        self.importer_registry.source_hashes()
    }

    fn validate_registry_for_mode(&self) -> Result<(), AssetRegistryError> {
        self.importer_registry
            .catalog()
            .validate_registry_for_target(
                &self.registry,
                &self.target,
                self.registry_validation_mode == RegistryValidationMode::TolerateUnbound,
            )
            .map(|_| ())
    }

    fn ensure_write(&mut self) -> Result<(), AssetRegistryError> {
        if self.write.is_some() {
            return Ok(());
        }
        let project_root = self.project_root.canonicalize()?;
        let asset_dir = project_root.join("assets");
        let mut write = ProjectImportStore::begin_write(&project_root)?;
        match asset_dir.symlink_metadata() {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let has_project_sources = write.registry().all_entries().iter().any(|entry| {
                    entry.key().scheme() == "project"
                        && std::path::Path::new(entry.key().path_without_scheme()).starts_with("assets")
                });
                if has_project_sources {
                    return Err(AssetRegistryError::Import(format!(
                        "project asset root `{}` is missing but its registry still contains project sources; \
                         restore the directory before importing",
                        asset_dir.display()
                    )));
                }
                std::fs::create_dir(&asset_dir)?;
            }
            Err(error) => return Err(error.into()),
        }
        let asset_metadata = asset_dir.symlink_metadata()?;
        if asset_metadata.file_type().is_symlink() || !asset_metadata.is_dir() {
            return Err(AssetRegistryError::Import(format!(
                "project asset root `{}` must be a non-symlink directory",
                asset_dir.display()
            )));
        }
        let canonical_asset_dir = asset_dir.canonicalize()?;
        if canonical_asset_dir != asset_dir || !canonical_asset_dir.starts_with(&project_root) {
            return Err(AssetRegistryError::Import(format!(
                "project asset root `{}` must be canonical and contained by project root `{}`",
                asset_dir.display(),
                project_root.display()
            )));
        }
        self.project_root = project_root;
        self.asset_dir = canonical_asset_dir;
        write.collect_unreferenced_objects()?;
        self.registry = write.registry().clone();
        self.manifest = write
            .manifest(&self.target)
            .cloned()
            .unwrap_or_else(|| ImportManifest::new(self.target.clone()));
        self.importer_registry
            .materialize_registry_defaults(&mut self.registry)?;
        self.validate_registry_for_mode()?;
        self.snapshot = None;
        let hashes = self.importer_registry.source_hashes();
        hashes.load(&self.project_root);
        let (hashes, root) = (Arc::clone(hashes), self.project_root.clone());
        write.hash_objects_with(move |path, file| hashes.hash_object(&root, path, file));
        self.write = Some(write);
        Ok(())
    }
}

#[cfg(all(test, feature = "import-worker-fixtures"))]
#[path = "tests/pipeline/mod.rs"]
mod tests;
