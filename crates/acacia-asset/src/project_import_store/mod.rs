use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use acacia_core::AssetId;

use crate::{AssetRegistry, AssetRegistryError, ImportManifest, ImportRecord, ImportTarget};

mod layout;
mod read;
mod schema;
mod secure_fs;
mod transaction;

pub use transaction::{
    ProjectImportPreparedOutput, ProjectImportPreparedSavepoint, ProjectImportSavepoint,
    ProjectImportWrite,
};

/// One structurally validated immutable project-import generation.
///
/// Registry and target manifests always come from the same generation selected
/// by HEAD. Missing or content-mismatched regular artifacts remain observable
/// as stale records so the import pipeline can rebuild them.
pub struct ProjectImportStore {
    root: PathBuf,
    generation_sha256: Option<String>,
    registry: AssetRegistry,
    manifests: BTreeMap<String, ImportManifest>,
}

impl ProjectImportStore {
    pub fn open(project_root: impl AsRef<Path>) -> Result<Self, AssetRegistryError> {
        let layout = layout::StoreLayout::resolve(project_root.as_ref())?;
        read::load_current(&layout)
    }

    pub fn begin_write(
        project_root: impl AsRef<Path>,
    ) -> Result<ProjectImportWrite, AssetRegistryError> {
        ProjectImportWrite::begin(project_root.as_ref())
    }

    pub fn activate_generation(
        project_root: impl AsRef<Path>,
        generation_sha256: &str,
    ) -> Result<Self, AssetRegistryError> {
        ProjectImportWrite::begin(project_root.as_ref())?.activate(generation_sha256)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn head_path(&self) -> PathBuf {
        self.root.join(layout::HEAD_FILE)
    }

    pub fn generation_sha256(&self) -> Option<&str> {
        self.generation_sha256.as_deref()
    }

    pub fn registry(&self) -> &AssetRegistry {
        &self.registry
    }

    pub fn manifest(&self, target: &ImportTarget) -> Option<&ImportManifest> {
        self.manifests.get(&target.cache_key())
    }

    /// Return a currently validated artifact path.
    ///
    /// Filesystem state can change after this method returns. Consumers that
    /// need verified bytes should use [`Self::read_output`].
    pub fn output_path(
        &self,
        target: &ImportTarget,
        asset_id: AssetId,
    ) -> Result<Option<PathBuf>, AssetRegistryError> {
        let Some(manifest) = self.manifest(target) else {
            return Ok(None);
        };
        let Some(output) = manifest.output(asset_id) else {
            return Ok(None);
        };
        Ok(Some(read::validated_output_path(
            &self.root, target, output,
        )?))
    }

    pub fn read_output(
        &self,
        target: &ImportTarget,
        asset_id: AssetId,
    ) -> Result<Option<Vec<u8>>, AssetRegistryError> {
        let Some(manifest) = self.manifest(target) else {
            return Ok(None);
        };
        let Some(output) = manifest.output(asset_id) else {
            return Ok(None);
        };
        Ok(Some(read::read_output_bytes(&self.root, target, output)?))
    }

    pub fn record_outputs_are_valid(
        &self,
        target: &ImportTarget,
        record: &ImportRecord,
    ) -> Result<bool, AssetRegistryError> {
        if record.outputs.is_empty() {
            return Ok(false);
        }
        for output in &record.outputs {
            if !read::output_is_valid(&self.root, target, output)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(crate) fn from_parts(
        root: PathBuf,
        generation_sha256: Option<String>,
        registry: AssetRegistry,
        manifests: BTreeMap<String, ImportManifest>,
    ) -> Self {
        Self {
            root,
            generation_sha256,
            registry,
            manifests,
        }
    }
}

#[cfg(test)]
mod tests;
