use std::{
    path::PathBuf,
    sync::Mutex,
    task::Waker,
    time::{Duration, Instant},
};

use acacia_fs::watch::EventWatcher;
pub use acacia_fs::watch::{WatchBatch, notify as watch_notify};

pub struct AssetWatcher {
    watcher: Mutex<EventWatcher>,
    root: PathBuf,
    rescan_at: Mutex<Option<Instant>>,
}

impl acacia_ecs::Resource for AssetWatcher {}

impl AssetWatcher {
    pub fn new(watch_dir: impl Into<PathBuf>) -> Result<Self, watch_notify::Error> {
        let mut watcher = EventWatcher::new(Duration::from_millis(400))?;
        let root = watch_dir.into();
        watcher.watch(&root, watch_notify::RecursiveMode::Recursive)?;
        Ok(Self {
            watcher: Mutex::new(watcher),
            root,
            rescan_at: Mutex::new(None),
        })
    }

    pub fn drain(&self) -> Vec<WatchBatch> {
        self.watcher.lock().expect("asset watcher poisoned").drain()
    }

    /// Wake `waker` when `drain` has a batch to hand over, as
    /// `EventWatcher::set_waker` does.
    pub fn set_waker(&self, waker: Waker) {
        self.watcher.lock().expect("asset watcher poisoned").set_waker(waker);
    }

    pub fn request_rescan(&self) {
        self.rescan_at
            .lock()
            .expect("rescan state poisoned")
            .get_or_insert_with(Instant::now);
    }

    pub(crate) fn take_due_rescan(&self) -> bool {
        let mut pending = self.rescan_at.lock().expect("rescan state poisoned");
        if pending.is_some_and(|at| at <= Instant::now()) {
            *pending = None;
            true
        } else {
            false
        }
    }

    pub(crate) fn retry_rescan(&self) {
        *self.rescan_at.lock().expect("rescan state poisoned") = Some(Instant::now() + Duration::from_millis(400));
    }

    pub(crate) fn rearm(&self) -> Result<(), watch_notify::Error> {
        self.watcher
            .lock()
            .expect("asset watcher poisoned")
            .watch(&self.root, watch_notify::RecursiveMode::Recursive)
    }
}

#[cfg(test)]
#[path = "tests/watcher/mod.rs"]
mod tests;
