use std::path::PathBuf;

use acacia_asset::{AssetRegistry, ImportManifest, Importer, PlatformProfile};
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

pub use fingerprint::compute_input_fingerprint;

pub struct ImportPipeline {
    registry: AssetRegistry,
    manifest: ImportManifest,
    importer_registry: ImporterRegistry,
    cache_dir: PathBuf,
    asset_dir: PathBuf,
    active_profile: PlatformProfile,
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
    pub skipped: bool,
}

impl ImportPipeline {
    /// Construct a pipeline with the default `desktop` platform profile.
    pub fn new(asset_dir: impl Into<PathBuf>, cache_dir: impl Into<PathBuf>) -> Self {
        Self::with_profile(asset_dir, cache_dir, PlatformProfile::default())
    }

    /// Construct a pipeline targeting a specific profile. The cache directory
    /// is split per profile, so building for `desktop` and `mobile` from the
    /// same project produces disjoint artifact sets.
    pub fn with_profile(
        asset_dir: impl Into<PathBuf>,
        cache_dir: impl Into<PathBuf>,
        active_profile: PlatformProfile,
    ) -> Self {
        Self::with_importer_registry(
            asset_dir,
            cache_dir,
            active_profile,
            ImporterRegistry::new(),
        )
    }

    pub(crate) fn with_importer_registry(
        asset_dir: impl Into<PathBuf>,
        cache_dir: impl Into<PathBuf>,
        active_profile: PlatformProfile,
        importer_registry: ImporterRegistry,
    ) -> Self {
        Self {
            registry: AssetRegistry::new(),
            manifest: ImportManifest::new(),
            importer_registry,
            cache_dir: cache_dir.into(),
            asset_dir: asset_dir.into(),
            active_profile,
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

    pub fn active_profile(&self) -> &PlatformProfile {
        &self.active_profile
    }

    /// Return the per-profile cache file path for a given asset ID.
    ///
    /// `{cache_dir}/{profile_name}/{asset_id}.bin`
    pub fn cache_path(&self, id: AssetId) -> PathBuf {
        self.cache_dir
            .join(&self.active_profile.name)
            .join(format!("{}.bin", id))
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
