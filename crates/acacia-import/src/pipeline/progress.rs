use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use acacia_asset::Sha256Digest;
use acacia_core::AssetId;

use super::ImportOutcome;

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
    ActionCompleted {
        action: ImportBatchAction,
        completed: usize,
        total: usize,
        completion: ImportBatchActionCompletion,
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
        Self {
            cancellation,
            progress,
        }
    }

    pub(crate) fn emit(&mut self, event: ImportBatchProgress) {
        (self.progress)(event);
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancellation.is_cancelled()
    }
}

pub(crate) enum ImportBatchRun {
    Completed(Vec<ImportOutcome>),
    Cancelled,
}
