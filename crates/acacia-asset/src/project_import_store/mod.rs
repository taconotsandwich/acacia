use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use acacia_core::AssetId;

use crate::{
    AssetRegistry, AssetRegistryError, ImportManifest, ImportRecord, ImportTarget, Sha256Digest,
};

mod garbage_collection;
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
/// by HEAD. Missing or content-mismatched regular objects remain observable
/// as stale records so the import pipeline can rebuild them.
pub struct ProjectImportStore {
    root: PathBuf,
    generation_sha256: Option<Sha256Digest>,
    registry: AssetRegistry,
    manifests: BTreeMap<String, ImportManifest>,
}

impl ProjectImportStore {
    pub fn open(project_root: impl AsRef<Path>) -> Result<Self, AssetRegistryError> {
        let layout = layout::StoreLayout::resolve(project_root.as_ref())?;
        read::load_current(&layout)
    }

    pub fn open_generation(
        project_root: impl AsRef<Path>,
        generation_sha256: &Sha256Digest,
    ) -> Result<Self, AssetRegistryError> {
        let layout = layout::StoreLayout::resolve(project_root.as_ref())?;
        read::load_exact(&layout, generation_sha256)
    }

    pub fn begin_write(
        project_root: impl AsRef<Path>,
    ) -> Result<ProjectImportWrite, AssetRegistryError> {
        ProjectImportWrite::begin(project_root.as_ref())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn head_path(&self) -> PathBuf {
        self.root.join(layout::HEAD_FILE)
    }

    pub fn generation_sha256(&self) -> Option<&Sha256Digest> {
        self.generation_sha256.as_ref()
    }

    pub fn registry(&self) -> &AssetRegistry {
        &self.registry
    }

    pub fn manifest(&self, target: &ImportTarget) -> Option<&ImportManifest> {
        self.manifests.get(&target.cache_key())
    }

    pub fn object_path(&self, object_sha256: &Sha256Digest) -> PathBuf {
        layout::object_path(&self.root, object_sha256)
    }

    /// Return a currently validated object path.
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
        Ok(Some(read::validated_output_path(&self.root, output)?))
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
        Ok(Some(read::read_output_bytes(&self.root, output)?))
    }

    pub fn record_outputs_are_valid(
        &self,
        record: &ImportRecord,
    ) -> Result<bool, AssetRegistryError> {
        read::record_outputs_are_valid(&self.root, record)
    }

    pub(crate) fn from_parts(
        root: PathBuf,
        generation_sha256: Option<Sha256Digest>,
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
mod garbage_collection_tests;
#[cfg(test)]
mod object_tests;
#[cfg(test)]
mod tests;
