use acacia_asset::{ImportRole, ProjectImportStore};
use acacia_import_protocol::{ImportFailure, ImportFailureKind};

use crate::pipeline::{ImportBatchCancellation, ImportBatchCompletion, ImportBatchProgress};

use super::ProjectImportService;

/// What preparing the editor's import target had to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorTargetHeal {
    /// The store holds current editor outputs, so no import batch ran.
    AlreadyImported,
    /// The store held no manifest for any target.
    FirstImport { imported: usize },
    /// The store held manifests, but none for the editor.
    ImportedForOtherTargetsOnly { imported: usize },
    /// The generation came from the tracked baseline, so the manifests are
    /// real and not one of the objects they name is on this machine yet.
    FirstImportOnThisMachine { imported: usize },
    /// The editor target exists, but sources were added, removed, or became
    /// stale since the last import.
    RefreshedStale { imported: usize },
}

/// Why an editor-target preparation is running an import batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorTargetImportReason {
    FirstImport,
    ImportedForOtherTargetsOnly,
    FirstImportOnThisMachine,
    RefreshingChanged,
}

/// Progress reported while preparing the editor's import target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorTargetPreparationProgress {
    Checking,
    Importing(EditorTargetImportReason),
    Batch(ImportBatchProgress),
}

impl ProjectImportService {
    /// Prepare current imported outputs for the editor's own target.
    ///
    /// A project imported only for a shipping target carries no editor manifest,
    /// and a tracked baseline carries manifests without machine-local objects.
    /// When the editor manifest is already present on this machine, this checks
    /// for added, deleted, and stale sources and runs one incremental batch
    /// only when something needs reconciliation.
    pub fn prepare_editor_target(&self) -> Result<EditorTargetHeal, ImportFailure> {
        let cancellation = ImportBatchCancellation::new();
        self.prepare_editor_target_with_cancellation(&cancellation, |_| {})
    }

    /// [`Self::prepare_editor_target`], reporting preparation and batch
    /// progress to `progress`.
    pub fn prepare_editor_target_with_progress(
        &self,
        progress: impl FnMut(EditorTargetPreparationProgress),
    ) -> Result<EditorTargetHeal, ImportFailure> {
        let cancellation = ImportBatchCancellation::new();
        self.prepare_editor_target_with_cancellation(&cancellation, progress)
    }

    /// [`Self::prepare_editor_target_with_progress`], stopping when
    /// `cancellation` is triggered.
    pub fn prepare_editor_target_with_cancellation(
        &self,
        cancellation: &ImportBatchCancellation,
        mut progress: impl FnMut(EditorTargetPreparationProgress),
    ) -> Result<EditorTargetHeal, ImportFailure> {
        if self.inner.target.role() != ImportRole::Editor {
            return Err(self.catalog_failure(
                ImportFailureKind::InvalidInput,
                format!(
                    "editor target preparation requires an editor import target, got {}",
                    self.inner.target.cache_key()
                ),
            ));
        }
        if cancellation.is_cancelled() {
            return Err(self.catalog_failure(ImportFailureKind::Canceled, "editor target preparation canceled"));
        }
        progress(EditorTargetPreparationProgress::Checking);
        let store = ProjectImportStore::open(&self.inner.project_root)
            .map_err(|error| self.catalog_failure(ImportFailureKind::StoreRejected, error))?;
        let from_baseline = store.is_baseline();
        let had_editor_target = !from_baseline && store.manifest(&self.inner.target).is_some();
        let had_other_targets = store.has_manifests();
        drop(store);

        if had_editor_target && !self.has_pending_changes()? {
            return Ok(EditorTargetHeal::AlreadyImported);
        }

        let reason = if had_editor_target {
            EditorTargetImportReason::RefreshingChanged
        } else if from_baseline {
            EditorTargetImportReason::FirstImportOnThisMachine
        } else if had_other_targets {
            EditorTargetImportReason::ImportedForOtherTargetsOnly
        } else {
            EditorTargetImportReason::FirstImport
        };
        progress(EditorTargetPreparationProgress::Importing(reason));
        let outcomes = match self.import_all_with_progress(cancellation, |event| {
            progress(EditorTargetPreparationProgress::Batch(event));
        })? {
            ImportBatchCompletion::Published { outcomes, .. } => outcomes,
            ImportBatchCompletion::Cancelled => {
                return Err(self.catalog_failure(ImportFailureKind::Canceled, "editor target preparation canceled"));
            }
        };
        let imported = outcomes.iter().filter(|outcome| !outcome.is_skipped()).count();
        Ok(match reason {
            EditorTargetImportReason::RefreshingChanged => EditorTargetHeal::RefreshedStale { imported },
            EditorTargetImportReason::FirstImportOnThisMachine => {
                EditorTargetHeal::FirstImportOnThisMachine { imported }
            }
            EditorTargetImportReason::ImportedForOtherTargetsOnly => {
                EditorTargetHeal::ImportedForOtherTargetsOnly { imported }
            }
            EditorTargetImportReason::FirstImport => EditorTargetHeal::FirstImport { imported },
        })
    }

    fn has_pending_changes(&self) -> Result<bool, ImportFailure> {
        let mut transaction = self.begin()?;
        transaction.has_pending_changes()
    }
}
