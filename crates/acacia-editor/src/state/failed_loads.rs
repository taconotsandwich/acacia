//! The imported outputs the editor failed to load and has not handed to the
//! import service yet.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use acacia_asset::FailedLoad;

use super::EditorState;

/// Reports arrive through `&EditorState`, from snapshot reads and node
/// instance expansion as much as from commands, so the queue sits behind a
/// lock. Every clone of a state reports into the one queue the session
/// drains, and the queue takes no part in comparing states.
#[derive(Clone, Default)]
pub(crate) struct FailedLoadQueue(Arc<Mutex<Vec<FailedLoad>>>);

impl FailedLoadQueue {
    pub(crate) fn push(&self, failed: FailedLoad) {
        self.lock().push(failed);
    }

    pub(crate) fn take(&self) -> Vec<FailedLoad> {
        std::mem::take(&mut *self.lock())
    }

    fn lock(&self) -> MutexGuard<'_, Vec<FailedLoad>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl PartialEq for FailedLoadQueue {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl std::fmt::Debug for FailedLoadQueue {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("FailedLoadQueue")
            .field(&self.lock().len())
            .finish()
    }
}

impl EditorState {
    /// Note that an imported output failed to load, for the host to have the
    /// import service clear its cache entry and import it again from source
    /// (`EditorSession::take_failed_loads`). Whatever decodes an imported
    /// output in the editor reports a failure here as well as showing it;
    /// the host asks once per object a session.
    pub fn report_failed_load(&self, failed: FailedLoad) {
        self.failed_loads.push(failed);
    }

    pub(crate) fn take_failed_loads(&self) -> Vec<FailedLoad> {
        self.failed_loads.take()
    }
}
