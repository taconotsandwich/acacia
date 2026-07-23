use std::path::PathBuf;

use acacia_asset::{AssetRegistry, ImportManifest, ImportTarget, Importer};
use acacia_core::AssetId;

use crate::registry::{ImporterRegistrationError, ImporterRegistry};

#[path = "pipeline/cache_rollback.rs"]
mod cache_rollback;
#[path = "pipeline/discovery.rs"]
mod discovery;
#[path = "pipeline/fingerprint.rs"]
mod fingerprint;
#[path = "pipeline/importers.rs"]
mod importers;
#[path = "pipeline/operations.rs"]
mod operations;
#[path = "pipeline/paths.rs"]
mod paths;
#[path = "pipeline/stale.rs"]
mod stale;
#[path = "pipeline/state.rs"]
mod state;
#[path = "pipeline/writer_lease.rs"]
mod writer_lease;

pub use fingerprint::{compose_importer_fingerprint_salt, compute_input_fingerprint};
pub use state::write_empty_import_manifest;

pub struct ImportPipeline {
    registry: AssetRegistry,
    manifest: ImportManifest,
    importer_registry: ImporterRegistry,
    cache_dir: PathBuf,
    asset_dir: PathBuf,
    target: ImportTarget,
    writer_lease: Option<writer_lease::ProjectImportWriterLease>,
}

impl acacia_ecs::Resource for ImportPipeline {}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ImportOptions {
    pub force: bool,
    pub importer_id: Option<String>,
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
    pub output_hash: String,
    pub dependencies: Vec<AssetId>,
}

impl ImportOutcome {
    pub fn is_skipped(&self) -> bool {
        !self.executed
    }

    pub fn changed_asset_ids(&self) -> impl Iterator<Item = AssetId> + '_ {
        self.artifacts.iter().filter_map(|artifact| {
            (artifact.kind != ArtifactChangeKind::Unchanged).then_some(artifact.asset_id)
        })
    }
}

impl ImportPipeline {
    /// Construct a pipeline for the editor host target.
    pub fn new(asset_dir: impl Into<PathBuf>, cache_dir: impl Into<PathBuf>) -> Self {
        Self::with_target(asset_dir, cache_dir, ImportTarget::default())
    }

    /// Construct a pipeline targeting an exact import configuration.
    pub fn with_target(
        asset_dir: impl Into<PathBuf>,
        cache_dir: impl Into<PathBuf>,
        target: ImportTarget,
    ) -> Self {
        Self::with_importer_registry(asset_dir, cache_dir, target, ImporterRegistry::new())
    }

    pub(crate) fn with_importer_registry(
        asset_dir: impl Into<PathBuf>,
        cache_dir: impl Into<PathBuf>,
        target: ImportTarget,
        importer_registry: ImporterRegistry,
    ) -> Self {
        Self {
            registry: AssetRegistry::new(),
            manifest: ImportManifest::new(),
            importer_registry,
            cache_dir: cache_dir.into(),
            asset_dir: asset_dir.into(),
            target,
            writer_lease: None,
        }
    }

    pub fn register_importer(
        &mut self,
        importer: impl Importer,
    ) -> Result<(), ImporterRegistrationError> {
        self.importer_registry.register(importer)
    }

    pub fn asset_dir(&self) -> &std::path::Path {
        &self.asset_dir
    }

    pub fn target(&self) -> &ImportTarget {
        &self.target
    }

    pub fn output_path(&self, id: AssetId) -> Option<PathBuf> {
        self.manifest
            .output_for_profile(id, &self.target.cache_key())
            .map(|output| PathBuf::from(&output.output_path))
    }

    pub fn registry(&self) -> &AssetRegistry {
        &self.registry
    }

    pub fn manifest(&self) -> &ImportManifest {
        &self.manifest
    }
}

#[cfg(test)]
mod tests;
