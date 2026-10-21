use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use acacia_editor::project::{BuildCancelHandle, PlatformBuildError};
use acacia_editor::session::EditorSession;

use super::ImportWatcher;

pub(crate) const WAITING_FOR_IMPORTS: &str = "Waiting for background imports.";

// Only the build worker owns a strong reference between ticks. Dropping it
// releases the watcher on success, failure, cancellation and unwind alike.
pub(crate) struct BuildImportHandoff {
    ready: Arc<AtomicBool>,
}

impl BuildImportHandoff {
    pub(crate) fn is_ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }

    pub(crate) fn wait(&self, cancel: &BuildCancelHandle) -> Result<(), PlatformBuildError> {
        loop {
            if cancel.is_cancelled() {
                return Err(PlatformBuildError::Cancelled);
            }
            if self.is_ready() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    }
}

impl ImportWatcher {
    pub(crate) fn build_handoff(&mut self) -> BuildImportHandoff {
        let ready = Arc::new(AtomicBool::new(
            self.in_flight.is_none() && !self.dependency_index_retry_in_flight,
        ));
        self.build_handoff = Some(Arc::downgrade(&ready));
        BuildImportHandoff { ready }
    }

    pub(super) fn handoff_to_build(&self) -> bool {
        let Some(ready) = self.build_handoff.as_ref().and_then(Weak::upgrade) else {
            return false;
        };
        if self.in_flight.is_none() && !self.dependency_index_retry_in_flight {
            ready.store(true, Ordering::Release);
        }
        true
    }

    // Synchronous editor build calls must also drain terminal delivery. Keep
    // the asset changes for the next UI tick, which refreshes renderers and
    // delivers the asset postprocessors.
    pub(crate) fn advance_build_handoff(&mut self, session: &mut EditorSession) {
        let changes = self.drain_worker_messages(session);
        self.handoff_changes.extend(changes);
        self.handoff_to_build();
    }
}
