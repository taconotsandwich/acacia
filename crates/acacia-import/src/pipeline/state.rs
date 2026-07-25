use acacia_asset::ImportManifest;
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use super::failure::project_failure;
use super::ImportPipeline;

impl ImportPipeline {
    /// Acquire the project import transaction and load one exact generation.
    ///
    /// The writer lock remains held until `save_state` commits or the pipeline
    /// is dropped.
    pub fn load_state(&mut self) -> Result<(), ImportFailure> {
        self.ensure_write().map_err(|error| {
            project_failure(
                &self.project_root,
                &self.target,
                ImportFailurePhase::Preparation,
                ImportFailureKind::StoreRejected,
                error,
            )
        })
    }

    /// Commit registry, this target manifest, and artifacts as one generation.
    pub fn save_state(&mut self) -> Result<(), ImportFailure> {
        self.load_state()?;
        self.importer_registry
            .validate_registry(&self.registry)
            .map_err(|error| {
                project_failure(
                    &self.project_root,
                    &self.target,
                    ImportFailurePhase::Publication,
                    ImportFailureKind::StoreRejected,
                    error,
                )
            })?;
        let mut write = self
            .write
            .take()
            .expect("ensure_write installs a project import transaction");
        *write.registry_mut() = self.registry.clone();
        *write.manifest_mut(&self.target) = self.manifest.clone();
        let snapshot = write.commit().map_err(|error| {
            project_failure(
                &self.project_root,
                &self.target,
                ImportFailurePhase::Publication,
                ImportFailureKind::StoreRejected,
                error,
            )
        })?;
        self.registry = snapshot.registry().clone();
        self.manifest = snapshot
            .manifest(&self.target)
            .cloned()
            .unwrap_or_else(|| ImportManifest::new(self.target.clone()));
        self.snapshot = Some(snapshot);
        Ok(())
    }
}
