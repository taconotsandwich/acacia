//! Where a worker thread goes when teardown walks away from it.
//!
//! Teardown is bounded, so a worker that does not answer in time is detached
//! rather than joined, and it releases what it owns as it exits. A test that
//! measures the process after teardown has to wait for that exit, and a
//! dropped handle leaves nothing to wait on, so under test the handle is kept.

use std::thread::JoinHandle;

#[cfg(test)]
use std::sync::{Mutex, PoisonError};

#[cfg(test)]
static DETACHED: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());

/// Let `worker` finish on its own, without waiting for it.
#[cfg(not(test))]
pub(crate) fn detach(worker: JoinHandle<()>) {
    drop(worker);
}

/// Let `worker` finish on its own, keeping its handle for [`join_detached`].
///
/// Workers that have already finished are joined on the way, so tests that
/// never measure do not accumulate them.
#[cfg(test)]
pub(crate) fn detach(worker: JoinHandle<()>) {
    let mut detached = DETACHED.lock().unwrap_or_else(PoisonError::into_inner);
    for finished in detached.extract_if(.., |handle| handle.is_finished()) {
        let _ = finished.join();
    }
    detached.push(worker);
}

/// Wait for every worker detached so far to exit.
///
/// Only for a process whose detached workers all finish: one blocked for good
/// blocks this too.
#[cfg(test)]
pub(crate) fn join_detached() {
    let detached = std::mem::take(&mut *DETACHED.lock().unwrap_or_else(PoisonError::into_inner));
    for worker in detached {
        let _ = worker.join();
    }
}
