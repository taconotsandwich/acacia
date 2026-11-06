use std::{
    path::Path,
    sync::{Mutex, mpsc},
    time::{Duration, Instant},
};

pub use notify_debouncer_full::{DebouncedEvent, notify};
use notify_debouncer_full::{Debouncer, new_debouncer_opt};

mod identity;
mod observed;
mod pending;
use identity::ObservedCache;
use observed::ObservedWatcher;
use pending::{Message, PendingEvents};

pub type WatchBatch = notify_debouncer_full::DebounceEventResult;

/// Owns one native watcher and publishes coalesced events after per-path quiet.
pub struct EventWatcher {
    debouncer: Option<Debouncer<ObservedWatcher, ObservedCache>>,
    pending: Mutex<PendingEvents>,
}

impl EventWatcher {
    pub fn new(quiet: Duration) -> notify::Result<Self> {
        if quiet.is_zero() {
            return Err(notify::Error::generic("watch quiet period must be nonzero"));
        }
        let (sender, receiver) = mpsc::channel();
        let config = notify::Config::default();
        // Construct the native backend first: upstream starts its debounce
        // thread before invoking Watcher::new and cannot stop it on failure.
        let activity = observed::Construction::new(sender.clone(), config)?;
        let cache = ObservedCache::new(sender.clone());
        let debouncer = new_debouncer_opt(
            quiet,
            None,
            move |batch| {
                let _ = sender.send(Message::Batch(batch));
            },
            cache,
            config,
        )?;
        drop(activity);
        Ok(Self {
            debouncer: Some(debouncer),
            pending: Mutex::new(PendingEvents::new(receiver, quiet)),
        })
    }

    pub fn watch(&mut self, path: &Path, mode: notify::RecursiveMode) -> notify::Result<()> {
        self.debouncer
            .as_mut()
            .expect("live watcher")
            .watch(path, mode)
    }

    pub fn unwatch(&mut self, path: &Path) -> notify::Result<()> {
        self.debouncer.as_mut().expect("live watcher").unwatch(path)
    }

    pub fn drain(&self) -> Vec<WatchBatch> {
        self.pending
            .lock()
            .expect("watch queue poisoned")
            .drain(Instant::now())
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
