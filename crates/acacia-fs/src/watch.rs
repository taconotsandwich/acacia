use std::{
    path::Path,
    sync::{Arc, Mutex, mpsc},
    task::Waker,
    time::{Duration, Instant},
};

pub use notify_debouncer_full::{DebouncedEvent, notify};
use notify_debouncer_full::{Debouncer, new_debouncer_opt};

mod identity;
mod observed;
mod pending;
mod settle;
use identity::ObservedCache;
use observed::ObservedWatcher;
use pending::{Message, PendingEvents};
use settle::Settler;

pub type WatchBatch = notify_debouncer_full::DebounceEventResult;

/// Owns one native watcher and publishes coalesced events after per-path quiet.
pub struct EventWatcher {
    debouncer: Option<Debouncer<ObservedWatcher, ObservedCache>>,
    pending: Arc<Mutex<PendingEvents>>,
    settler: Settler,
}

impl EventWatcher {
    pub fn new(quiet: Duration) -> notify::Result<Self> {
        if quiet.is_zero() {
            return Err(notify::Error::generic("watch quiet period must be nonzero"));
        }
        let (sender, receiver) = mpsc::channel();
        let config = notify::Config::default();
        // Construct the native backend first: it takes the sender its
        // observer reports to, which upstream's Watcher::new cannot pass.
        let activity = observed::Construction::new(sender.clone(), config.clone())?;
        let cache = ObservedCache::new(sender.clone());
        let pending = Arc::new(Mutex::new(PendingEvents::new(receiver, quiet)));
        let settler = Settler::spawn(pending.clone()).map_err(notify::Error::io)?;
        let batch_sent = settler.signal().clone();
        let debouncer = new_debouncer_opt(
            notify_debouncer_full::Config::default()
                .with_timeout(quiet)
                .with_notify_config(config),
            move |batch| {
                let _ = sender.send(Message::Batch(batch));
                batch_sent.raise();
            },
            cache,
        )?;
        drop(activity);
        Ok(Self {
            debouncer: Some(debouncer),
            pending,
            settler,
        })
    }

    pub fn watch(&mut self, path: &Path, mode: notify::RecursiveMode) -> notify::Result<()> {
        self.debouncer.as_mut().expect("live watcher").watch(path, mode)
    }

    pub fn unwatch(&mut self, path: &Path) -> notify::Result<()> {
        self.debouncer.as_mut().expect("live watcher").unwatch(path)
    }

    pub fn drain(&self) -> Vec<WatchBatch> {
        self.pending.lock().expect("watch queue poisoned").drain(Instant::now())
    }

    /// Wake `waker` when `drain` has a batch to hand over, so its owner can
    /// sleep instead of draining on a timer. It is woken once for what
    /// waits, and again only for a batch that becomes ready after a drain.
    pub fn set_waker(&self, waker: Waker) {
        self.pending.lock().expect("watch queue poisoned").set_waker(waker);
        self.settler.signal().raise();
    }
}

impl Drop for EventWatcher {
    fn drop(&mut self) {
        if let Some(debouncer) = self.debouncer.take() {
            debouncer.stop();
        }
    }
}

#[cfg(test)]
#[path = "tests/watch/mod.rs"]
mod tests;
