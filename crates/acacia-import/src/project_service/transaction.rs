use std::path::{Path, PathBuf};
use std::sync::MutexGuard;

use acacia_asset::{AssetKey, AssetRegistry, AssetRegistryError, ImportManifest, ImporterSettings, Sha256Digest};
use acacia_core::AssetId;
use acacia_import_protocol::ImportFailure;
use acacia_project::manifest::ImportCacheRetry;

use crate::pipeline::{
    CompiledAssetDiagnostic, ImportBatchCancellation, ImportBatchProgressReporter, ImportBatchRun, ImportOptions,
    ImportOutcome, ImportPipeline, ImportReport, Stage2PublishResult, merge_stage2_outcomes,
};

pub struct ProjectImportTransaction<'a> {
    pub(super) pipeline: MutexGuard<'a, Option<ImportPipeline>>,
    pub(super) baseline_registry: Option<AssetRegistry>,
    pub(super) baseline_manifest: Option<ImportManifest>,
    pub(super) finished: bool,
}

impl ProjectImportTransaction<'_> {
    pub fn base_generation_sha256(&self) -> Option<&Sha256Digest> {
        self.coordinator().base_generation_sha256()
    }

    pub fn registry(&self) -> &AssetRegistry {
        self.coordinator().registry()
    }

    pub fn manifest(&self) -> &ImportManifest {
        self.coordinator().manifest()
    }

    pub fn output_path(&self, id: AssetId) -> Result<Option<PathBuf>, AssetRegistryError> {
        self.coordinator().output_path(id)
    }

    pub fn import_all(&mut self) -> Result<Vec<ImportOutcome>, ImportFailure> {
        self.coordinator_mut().import_all()
    }

    pub fn import_file(&mut self, path: &Path) -> Result<ImportOutcome, ImportFailure> {
        self.coordinator_mut().import_file(path)
    }

    pub fn import_file_with_options(
        &mut self,
        path: &Path,
        options: ImportOptions,
    ) -> Result<ImportOutcome, ImportFailure> {
        self.coordinator_mut().import_file_with_options(path, options)
    }

    pub fn configure_importer_settings(
        &mut self,
        path: &Path,
        settings: ImporterSettings,
    ) -> Result<AssetId, ImportFailure> {
        self.coordinator_mut().configure_importer_settings(path, settings)
    }

    pub fn stale_assets(&mut self) -> Result<Vec<AssetId>, ImportFailure> {
        self.coordinator_mut().stale_assets()
    }

    pub(super) fn cache_retry(&self) -> ImportCacheRetry {
        self.coordinator().cache_retry()
    }

    pub(super) fn reimport_failed_load(
        &mut self,
        source: AssetKey,
        failure: ImportFailure,
    ) -> Result<Vec<ImportOutcome>, ImportFailure> {
        self.coordinator_mut().reimport_failed_load(source, failure)
    }

    pub(super) fn has_pending_changes(&mut self) -> Result<bool, ImportFailure> {
        self.coordinator_mut().has_pending_changes()
    }

    pub fn commit(self) -> Result<Sha256Digest, ImportFailure> {
        self.commit_report().map(|(generation, _)| generation)
    }

    pub fn commit_report(mut self) -> Result<(Sha256Digest, ImportReport), ImportFailure> {
        let generation = self.coordinator_mut().save_state()?;
        self.finished = true;
        let report = self.coordinator().last_report().clone();
        Ok((generation, report))
    }

    pub(super) fn commit_with_stage2(mut self) -> Result<(Sha256Digest, Option<Stage2PublishResult>), ImportFailure> {
        let generation = self.coordinator_mut().save_state()?;
        self.finished = true;
        let stage2 = self.coordinator_mut().take_last_stage2();
        Ok((generation, stage2))
    }

    pub(super) fn commit_batch(
        mut self,
        mut outcomes: Vec<ImportOutcome>,
        cancellation: &ImportBatchCancellation,
    ) -> Result<
        (
            Sha256Digest,
            Option<Sha256Digest>,
            Vec<ImportOutcome>,
            Vec<CompiledAssetDiagnostic>,
            ImportReport,
        ),
        ImportFailure,
    > {
        let base = self.base_generation_sha256().cloned();
        let generation = self
            .coordinator_mut()
            .save_state_with_cancellation(Some(cancellation))?;
        self.finished = true;
        let report = self.coordinator().last_report().clone();
        let compiled_diagnostics = if let Some(stage2) = self.coordinator_mut().take_last_stage2() {
            merge_stage2_outcomes(&mut outcomes, &stage2);
            stage2.compiled_diagnostics
        } else {
            Vec::new()
        };
        Ok((generation, base, outcomes, compiled_diagnostics, report))
    }

    pub(crate) fn is_asset_dir(&self, path: &Path) -> bool {
        self.coordinator().is_asset_dir(path)
    }

    pub(crate) fn registry_asset_path(&self, path: &Path) -> Result<String, AssetRegistryError> {
        self.coordinator().registry_asset_path(path)
    }

    pub(super) fn import_all_with_progress(
        &mut self,
        reporter: &mut ImportBatchProgressReporter<'_>,
    ) -> Result<ImportBatchRun, ImportFailure> {
        self.coordinator_mut().import_all_with_progress(reporter)
    }

    pub(super) fn import_files_with_progress(
        &mut self,
        paths: &[PathBuf],
        options: ImportOptions,
        reporter: &mut ImportBatchProgressReporter<'_>,
    ) -> Result<ImportBatchRun, ImportFailure> {
        self.coordinator_mut()
            .import_files_with_progress(paths, options, reporter)
    }

    fn coordinator(&self) -> &ImportPipeline {
        self.pipeline
            .as_ref()
            .expect("an import transaction retains its coordinator")
    }

    fn coordinator_mut(&mut self) -> &mut ImportPipeline {
        self.pipeline
            .as_mut()
            .expect("an import transaction retains its coordinator")
    }
}

impl Drop for ProjectImportTransaction<'_> {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let registry = self
            .baseline_registry
            .take()
            .expect("unfinished transaction retains baseline registry");
        let manifest = self
            .baseline_manifest
            .take()
            .expect("unfinished transaction retains baseline manifest");
        self.coordinator_mut().abort_state(registry, manifest);
        self.finished = true;
    }
}
