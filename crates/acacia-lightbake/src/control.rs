use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BakeProgress {
    pub completed: u64,
    pub total: u64,
    pub phase: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Lighting bake cancelled.")]
pub struct BakeCancelled;

/// Cooperative control shared by the CLI, saved-scene baker and editor worker.
#[derive(Clone, Default)]
pub struct BakeControl {
    cancelled: Arc<AtomicBool>,
    progress: Option<mpsc::Sender<BakeProgress>>,
    phase: &'static str,
}

impl BakeControl {
    /// A control that cancels once `cancelled` is set, as a caller that owns the
    /// flag sets it.
    pub fn with_cancellation(cancelled: Arc<AtomicBool>) -> Self {
        Self {
            cancelled,
            ..Self::default()
        }
    }

    pub fn with_progress(progress: mpsc::Sender<BakeProgress>) -> Self {
        Self {
            progress: Some(progress),
            ..Self::default()
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    pub fn checkpoint(&self) -> Result<(), BakeCancelled> {
        if self.cancelled.load(Ordering::Acquire) {
            Err(BakeCancelled)
        } else {
            Ok(())
        }
    }

    #[cfg(any(test, feature = "scene"))]
    pub(crate) fn phase(&self, phase: &'static str) -> Self {
        Self { phase, ..self.clone() }
    }

    pub(crate) fn report(&self, completed: usize, total: usize) {
        if let Some(progress) = &self.progress {
            let _ = progress.send(BakeProgress {
                completed: completed as u64,
                total: total as u64,
                phase: self.phase.to_string(),
            });
        }
    }
}
