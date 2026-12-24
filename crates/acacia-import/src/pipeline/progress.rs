use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use acacia_asset::{ImportProgressSink, ImportProgressUpdate, Sha256Digest};
use acacia_core::AssetId;

use super::{CompiledAssetDiagnostic, ImportOutcome};

#[derive(Clone, Default)]
pub struct ImportBatchCancellation {
    cancelled: Arc<AtomicBool>,
}

impl std::fmt::Debug for ImportBatchCancellation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ImportBatchCancellation")
            .field("cancelled", &self.is_cancelled())
            .finish()
    }
}

impl ImportBatchCancellation {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_flag(cancelled: Arc<AtomicBool>) -> Self {
        Self { cancelled }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportBatchAction {
    pub index: usize,
    pub asset_id: AssetId,
    pub importer_id: String,
    pub source_path: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImportBatchActionCompletion {
    Executed,
    Skipped,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ImportBatchProgress {
    Planning,
    PlanExpanded {
        source_paths: Vec<String>,
    },
    Planned {
        actions: Vec<ImportBatchAction>,
    },
    ActionStarted {
        action: ImportBatchAction,
    },
    /// Reports importer-defined progress for an action that is still running.
    ActionAdvanced {
        /// Identifies the running action that produced the update.
        action: ImportBatchAction,
        /// Describes the importer's current stage and position within it.
        update: ImportProgressUpdate,
    },
    ActionCompleted {
        action: ImportBatchAction,
        completed: usize,
        total: usize,
        completion: ImportBatchActionCompletion,
    },
    /// Reports that steps reading the import cache entries of these sources
    /// failed: the entries are cleared and the batch is planned again, with
    /// these sources imported from source.
    Retrying {
        source_paths: Vec<String>,
    },
    Publishing {
        completed: usize,
        total: usize,
    },
    Published {
        completed: usize,
        total: usize,
        generation_sha256: Sha256Digest,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ImportBatchCompletion {
    Published {
        outcomes: Vec<ImportOutcome>,
        generation_sha256: Sha256Digest,
        /// The generation the batch was built on, when its publisher knows
        /// it: the store's head when its transaction began. `None` for the
        /// first publish of a store.
        base_generation_sha256: Option<Sha256Digest>,
        compiled_diagnostics: Vec<CompiledAssetDiagnostic>,
    },
    Cancelled,
}

pub(crate) struct ImportBatchProgressReporter<'a> {
    cancellation: &'a ImportBatchCancellation,
    progress: &'a mut dyn FnMut(ImportBatchProgress),
}

impl<'a> ImportBatchProgressReporter<'a> {
    pub(crate) fn new(
        cancellation: &'a ImportBatchCancellation,
        progress: &'a mut dyn FnMut(ImportBatchProgress),
    ) -> Self {
        Self { cancellation, progress }
    }

    pub(crate) fn emit(&mut self, event: ImportBatchProgress) {
        (self.progress)(event);
    }

    pub(crate) fn action_sink<'reporter>(
        &'reporter mut self,
        action: &'reporter ImportBatchAction,
    ) -> ImportBatchActionProgressSink<'reporter, 'a> {
        ImportBatchActionProgressSink { reporter: self, action }
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancellation.is_cancelled()
    }

    pub(crate) fn cancellation(&self) -> ImportBatchCancellation {
        self.cancellation.clone()
    }
}

pub(crate) struct ImportBatchActionProgressSink<'reporter, 'callback> {
    reporter: &'reporter mut ImportBatchProgressReporter<'callback>,
    action: &'reporter ImportBatchAction,
}

impl ImportProgressSink for ImportBatchActionProgressSink<'_, '_> {
    fn report(&mut self, update: ImportProgressUpdate) {
        self.reporter.emit(ImportBatchProgress::ActionAdvanced {
            action: self.action.clone(),
            update,
        });
    }

    fn is_cancelled(&self) -> bool {
        self.reporter.is_cancelled()
    }
}

pub(crate) enum ImportBatchRun {
    Completed(Vec<ImportOutcome>),
    Cancelled,
}

#[cfg(test)]
#[path = "../tests/pipeline/progress.rs"]
mod tests;
