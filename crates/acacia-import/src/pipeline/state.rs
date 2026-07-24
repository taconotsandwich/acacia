use acacia_asset::{AssetRegistryError, ImportManifest};

use super::ImportPipeline;

impl ImportPipeline {
    /// Acquire the project import transaction and load one exact generation.
    ///
    /// The writer lock remains held until `save_state` commits or the pipeline
    /// is dropped.
    pub fn load_state(&mut self) -> Result<(), AssetRegistryError> {
        self.ensure_write()
    }

    /// Commit registry, this target manifest, and artifacts as one generation.
    pub fn save_state(&mut self) -> Result<(), AssetRegistryError> {
        self.ensure_write()?;
        self.importer_registry.validate_registry(&self.registry)?;
        let mut write = self
            .write
            .take()
            .expect("ensure_write installs a project import transaction");
        *write.registry_mut() = self.registry.clone();
        *write.manifest_mut(&self.target) = self.manifest.clone();
        let snapshot = write.commit()?;
        self.registry = snapshot.registry().clone();
        self.manifest = snapshot
            .manifest(&self.target)
            .cloned()
            .unwrap_or_else(|| ImportManifest::new(self.target.clone()));
        self.snapshot = Some(snapshot);
        Ok(())
    }
}
