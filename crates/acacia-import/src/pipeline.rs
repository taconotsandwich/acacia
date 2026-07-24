use std::path::PathBuf;

use acacia_asset::{
    AssetRegistry, AssetRegistryError, ImportManifest, ImportTarget, ProjectImportStore,
    ProjectImportWrite, Sha256Digest,
};
use acacia_core::AssetId;

use crate::registry::ImporterRegistry;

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
pub use fingerprint::{compose_importer_fingerprint_salt, compute_input_fingerprint};

pub struct ImportPipeline {
    registry: AssetRegistry,
    manifest: ImportManifest,
    importer_registry: ImporterRegistry,
    project_root: PathBuf,
    asset_dir: PathBuf,
    target: ImportTarget,
    write: Option<ProjectImportWrite>,
    snapshot: Option<ProjectImportStore>,
}

impl acacia_ecs::Resource for ImportPipeline {}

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
        self.artifacts.iter().filter_map(|artifact| {
            (artifact.kind != ArtifactChangeKind::Unchanged).then_some(artifact.asset_id)
        })
    }
}

impl ImportPipeline {
    pub(crate) fn with_importer_registry(
        project_root: impl Into<PathBuf>,
        target: ImportTarget,
        importer_registry: ImporterRegistry,
    ) -> Self {
        let project_root = project_root.into();
        Self {
            registry: AssetRegistry::new(),
            manifest: ImportManifest::new(target.clone()),
            importer_registry,
            asset_dir: project_root.join("assets"),
            project_root,
            target,
            write: None,
            snapshot: None,
        }
    }

    pub fn asset_dir(&self) -> &std::path::Path {
        &self.asset_dir
    }

    pub fn target(&self) -> &ImportTarget {
        &self.target
    }

    pub fn output_path(&self, id: AssetId) -> Result<Option<PathBuf>, AssetRegistryError> {
        if let Some(write) = &self.write {
            let Some(output) = self.manifest.output(id) else {
                return Ok(None);
            };
            return Ok(Some(write.object_path(&output.object_sha256)));
        }
        match &self.snapshot {
            Some(snapshot) => snapshot.output_path(&self.target, id),
            None => Ok(None),
        }
    }

    pub fn registry(&self) -> &AssetRegistry {
        &self.registry
    }

    pub fn manifest(&self) -> &ImportManifest {
        &self.manifest
    }

    fn ensure_write(&mut self) -> Result<(), AssetRegistryError> {
        if self.write.is_some() {
            return Ok(());
        }
        let write = ProjectImportStore::begin_write(&self.project_root)?;
        self.registry = write.registry().clone();
        self.manifest = write
            .manifest(&self.target)
            .cloned()
            .unwrap_or_else(|| ImportManifest::new(self.target.clone()));
        self.importer_registry.validate_registry(&self.registry)?;
        self.snapshot = None;
        self.write = Some(write);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
