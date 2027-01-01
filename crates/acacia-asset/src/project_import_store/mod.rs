use alloc::collections::BTreeMap;
use std::path::{Path, PathBuf};

use acacia_core::AssetId;

use crate::{AssetRegistry, AssetRegistryError, ImportManifest, ImportRecord, ImportTarget, Sha256Digest};

mod baseline;
mod checked_documents;
mod fence;
mod garbage_collection;
mod layout;
mod process_gate;
mod read;
mod schema;
mod secure_fs;
mod transaction;

pub use baseline::PublishedBaseline;
pub use fence::{ProjectImportWriteFence, same_file_identity};
pub use transaction::{
    ProjectImportCommitFailure, ProjectImportCommitLease, ProjectImportPreparedOutput, ProjectImportPreparedSavepoint,
    ProjectImportSavepoint, ProjectImportWrite,
};

/// A published import output that failed to load: the asset, the object its
/// bytes came from and what the loader reported. The import service clears
/// the import cache entry behind the object and imports its source again
/// (`ProjectImportService::retry_failed_load` in `acacia-import`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FailedLoad {
    pub asset_id: AssetId,
    pub object_sha256: Sha256Digest,
    pub message: String,
}

/// One structurally validated immutable project-import generation.
///
/// Registry and target manifests always come from the same generation selected
/// by HEAD. Missing or content-mismatched regular objects remain observable
/// as stale records so the import pipeline can rebuild them.
///
/// The generation can come from either import tree, but its objects only ever
/// come from the machine-local one, so the store carries both roots. A store
/// read from the tracked baseline names objects no checkout ships; they read
/// as stale records, which is exactly what asks the import pipeline to produce
/// them on this machine.
pub struct ProjectImportStore {
    root: PathBuf,
    objects_root: PathBuf,
    generation_sha256: Option<Sha256Digest>,
    registry: AssetRegistry,
    manifests: BTreeMap<String, ImportManifest>,
}

impl ProjectImportStore {
    pub fn open(project_root: impl AsRef<Path>) -> Result<Self, AssetRegistryError> {
        let layout = layout::StoreLayout::resolve(project_root.as_ref())?;
        // A missing live store means there is no writer to fence against, and
        // the tracked baseline it falls back to is read-only anyway.
        let fence = fence::ProjectImportFenceGuard::acquire_shared(&layout)?;
        let result = read::load_current(&layout);
        drop(fence);
        result
    }

    /// Open an immutable store without creating its writer-lock file.
    ///
    /// The caller must guarantee that no writer can mutate the store for the
    /// lifetime of the returned snapshot. This is intended for structurally
    /// validated resources embedded in signed application bundles.
    pub fn open_immutable(project_root: impl AsRef<Path>) -> Result<Self, AssetRegistryError> {
        let layout = layout::StoreLayout::resolve(project_root.as_ref())?;
        fence::reject_pending_marker(&layout)?;
        read::load_current(&layout)
    }

    pub fn open_generation(
        project_root: impl AsRef<Path>,
        generation_sha256: &Sha256Digest,
    ) -> Result<Self, AssetRegistryError> {
        let layout = layout::StoreLayout::resolve(project_root.as_ref())?;
        let fence = fence::ProjectImportFenceGuard::acquire_shared(&layout)?;
        let result = read::load_exact(&layout, generation_sha256);
        drop(fence);
        result
    }

    pub fn begin_write(project_root: impl AsRef<Path>) -> Result<ProjectImportWrite, AssetRegistryError> {
        ProjectImportWrite::begin(project_root.as_ref())
    }

    pub fn acquire_write_fence(project_root: impl AsRef<Path>) -> Result<ProjectImportWriteFence, AssetRegistryError> {
        ProjectImportWriteFence::acquire(project_root.as_ref())
    }

    pub fn restore_head_for_recovery(
        project_root: impl AsRef<Path>,
        generation_sha256: Option<&Sha256Digest>,
    ) -> Result<Self, AssetRegistryError> {
        ProjectImportWrite::begin(project_root.as_ref())?
            .into_commit_lease()
            .restore_head_for_recovery(generation_sha256)
    }

    /// Copy the generation the live store is at into the tracked baseline.
    ///
    /// Importing writes only the machine-local store, so this is how a new
    /// asset-id map reaches collaborators: a deliberate step whose result is
    /// what a checkout ships, never a side effect of running the editor.
    pub fn publish_baseline(project_root: impl AsRef<Path>) -> Result<PublishedBaseline, AssetRegistryError> {
        let layout = layout::StoreLayout::resolve(project_root.as_ref())?;
        // The shared lease keeps an importer from moving HEAD out from under
        // the generation being copied.
        let fence = fence::ProjectImportFenceGuard::acquire_shared(&layout)?;
        let result = baseline::publish(&layout);
        drop(fence);
        result
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Whether the tracked baseline, rather than the machine-local store, is
    /// what this generation was read from.
    ///
    /// The registry and manifests come from the baseline. Their objects are
    /// stored in the machine-local tree.
    pub fn is_baseline(&self) -> bool {
        self.root != self.objects_root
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

    /// Whether this generation holds a manifest for any target at all.
    ///
    /// Distinguishes a project that has never been imported from one imported
    /// for targets other than the one being asked about, which read the same
    /// through `manifest` alone.
    pub fn has_manifests(&self) -> bool {
        !self.manifests.is_empty()
    }

    pub fn object_path(&self, object_sha256: &Sha256Digest) -> PathBuf {
        layout::object_path(&self.objects_root, object_sha256)
    }

    /// Return a currently validated object path.
    ///
    /// Filesystem state can change after this method returns. Consumers that
    /// need verified bytes should use [`Self::read_output`].
    pub fn output_path(&self, target: &ImportTarget, asset_id: AssetId) -> Result<Option<PathBuf>, AssetRegistryError> {
        let Some(manifest) = self.manifest(target) else {
            return Ok(None);
        };
        let Some(output) = manifest.published_output(asset_id) else {
            return Ok(None);
        };
        Ok(Some(read::validated_object_path(
            &self.objects_root,
            &output.object_sha256,
            &read::hash_whole_object,
        )?))
    }

    pub fn read_output(&self, target: &ImportTarget, asset_id: AssetId) -> Result<Option<Vec<u8>>, AssetRegistryError> {
        let Some(manifest) = self.manifest(target) else {
            return Ok(None);
        };
        let Some(output) = manifest.published_output(asset_id) else {
            return Ok(None);
        };
        Ok(Some(read::read_object_bytes(
            &self.objects_root,
            &output.object_sha256,
        )?))
    }

    pub fn read_raw_output(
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
        Ok(Some(read::read_object_bytes(
            &self.objects_root,
            &output.object_sha256,
        )?))
    }

    pub fn read_shader_library(&self, target: &ImportTarget) -> Result<Option<Vec<u8>>, AssetRegistryError> {
        let Some(manifest) = self.manifest(target) else {
            return Ok(None);
        };
        let Some(library) = manifest.shader_library() else {
            return Ok(None);
        };
        Ok(Some(read::read_object_bytes(
            &self.objects_root,
            &library.object_sha256,
        )?))
    }

    /// The failed load of the output `target`'s manifest publishes for
    /// `asset_id`, which `message` reports, or `None` when it publishes none.
    pub fn failed_load(
        &self,
        target: &ImportTarget,
        asset_id: AssetId,
        message: impl Into<String>,
    ) -> Option<FailedLoad> {
        let output = self.manifest(target)?.published_output(asset_id)?;
        Some(FailedLoad {
            asset_id,
            object_sha256: output.object_sha256,
            message: message.into(),
        })
    }

    /// Whether every output of `record` is in the store with the content its
    /// digest names. Reads and hashes every byte.
    pub fn record_outputs_are_valid(&self, record: &ImportRecord) -> Result<bool, AssetRegistryError> {
        read::record_outputs_are_valid(&self.objects_root, record, &read::hash_whole_object)
    }

    pub(crate) fn from_parts(
        root: PathBuf,
        objects_root: PathBuf,
        generation_sha256: Option<Sha256Digest>,
        registry: AssetRegistry,
        manifests: BTreeMap<String, ImportManifest>,
    ) -> Self {
        Self {
            root,
            objects_root,
            generation_sha256,
            registry,
            manifests,
        }
    }
}

#[cfg(test)]
#[path = "../tests/project_import_store/baseline_tests/mod.rs"]
mod baseline_tests;
#[cfg(test)]
#[path = "../tests/project_import_store/fence_tests/mod.rs"]
mod fence_tests;
#[cfg(test)]
#[path = "../tests/project_import_store/garbage_collection_tests/mod.rs"]
mod garbage_collection_tests;
#[cfg(test)]
#[path = "../tests/project_import_store/integrity_tests/mod.rs"]
mod integrity_tests;
#[cfg(test)]
#[path = "../tests/project_import_store/object_tests/mod.rs"]
mod object_tests;
#[cfg(test)]
#[path = "../tests/project_import_store/os_metadata_tests/mod.rs"]
mod os_metadata_tests;
#[cfg(test)]
#[path = "../tests/project_import_store/mod.rs"]
mod tests;
