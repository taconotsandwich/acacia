use acacia_asset::{ImportManifest, Sha256Digest};
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use crate::morph_bindings::publish_morph_bindings;

use super::failure::project_failure;
use super::{ImportBatchCancellation, ImportPipeline};

impl ImportPipeline {
    /// Acquire the project import transaction and load one exact generation.
    ///
    /// The writer lock remains held until `save_state` commits or the pipeline
    /// is dropped.
    pub(crate) fn load_state(&mut self) -> Result<(), ImportFailure> {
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
    pub(crate) fn save_state(&mut self) -> Result<Sha256Digest, ImportFailure> {
        self.save_state_with_cancellation(None)
    }

    /// Commit registry, this target manifest, Stage 2 compiled shader/material
    /// outputs, and artifacts as one generation.
    pub(crate) fn save_state_with_cancellation(
        &mut self,
        cancellation: Option<&ImportBatchCancellation>,
    ) -> Result<Sha256Digest, ImportFailure> {
        let _span = tracing::info_span!(target: "acacia::import", "import_publish_commit").entered();
        let commit_started = std::time::Instant::now();
        self.load_state()?;
        self.validate_registry_for_mode().map_err(|error| {
            project_failure(
                &self.project_root,
                &self.target,
                ImportFailurePhase::Publication,
                ImportFailureKind::StoreRejected,
                error,
            )
        })?;
        self.save_source_hashes();
        let mut write = self
            .write
            .take()
            .expect("ensure_write installs a project import transaction");
        let previous_manifest = write.manifest(&self.target).cloned();
        let deleted_sources = write
            .registry()
            .all_entries()
            .iter()
            .filter(|entry| entry.key().fragment().is_none())
            .filter(|entry| self.registry.lookup(entry.id()).is_none())
            .map(|entry| entry.key().clone())
            .collect::<Vec<_>>();
        for source in deleted_sources {
            write.remove_source_records(&source);
        }
        let stage2 = self.run_stage2(&write, previous_manifest.as_ref(), cancellation)?;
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
        let generation_sha256 = snapshot
            .generation_sha256()
            .cloned()
            .expect("a committed project import store has an exact generation");
        self.registry = snapshot.registry().clone();
        self.manifest = snapshot
            .manifest(&self.target)
            .cloned()
            .unwrap_or_else(|| ImportManifest::new(self.target.clone()));
        self.snapshot = Some(snapshot);
        self.last_report.project_materials = stage2.report;
        self.last_report.compiled_diagnostics = stage2.compiled_diagnostics.clone();
        self.last_stage2 = Some(stage2);
        self.publish_generated_bindings();
        if let Some(started) = self.active_batch.started.take() {
            self.last_report.publish_ms += commit_started.elapsed().as_secs_f64() * 1000.0;
            self.last_report.total_ms = started.elapsed().as_secs_f64() * 1000.0;
        }
        Ok(generation_sha256)
    }

    /// Republish the generated-binding tree from the generation just committed.
    ///
    /// This is the one place every import path funnels through, so it is the one
    /// place the tree is reconciled. The generation is already durable when this
    /// runs and the tree is derived from it, so a failure here costs a stale set
    /// of descriptors until the next import and nothing else -- it must never
    /// turn a committed import into a reported failure.
    fn publish_generated_bindings(&self) {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return;
        };
        if let Err(error) = publish_morph_bindings(&self.project_root, &self.target, &self.manifest, snapshot) {
            tracing::warn!(
                %error,
                project_root = %self.project_root.display(),
                "could not publish generated morph bindings"
            );
        }
    }

    /// Keep the hashes this transaction took, whether it commits or not: they
    /// are of the sources, not of the generation. Only the holder of the write
    /// lock saves them.
    fn save_source_hashes(&self) {
        if self.write.is_some() {
            self.importer_registry.source_hashes().save(&self.project_root);
        }
    }

    pub(crate) fn abort_state(
        &mut self,
        baseline_registry: acacia_asset::AssetRegistry,
        baseline_manifest: ImportManifest,
    ) {
        self.save_source_hashes();
        self.write.take();
        self.registry = baseline_registry;
        self.manifest = baseline_manifest;
        self.snapshot = None;
        self.last_stage2 = None;
    }
}
