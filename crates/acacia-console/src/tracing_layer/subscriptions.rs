use std::sync::{Arc, Mutex, MutexGuard, Weak};

use crate::{LogCollectorSender, LogEntry};

/// Destinations that can join an already installed tracing layer.
#[derive(Clone, Default)]
pub struct ConsoleLogSubscriptions(Arc<Mutex<Vec<Weak<LogCollectorSender>>>>);

/// Keeps one destination registered until its owning application is dropped.
/// Dropping it waits for a delivery in flight on another thread, so the
/// destination receives nothing afterwards and its channel has closed by the
/// time the drop returns.
pub struct ConsoleLogSubscription {
    sender: Arc<LogCollectorSender>,
    subscriptions: ConsoleLogSubscriptions,
}

impl acacia_core::Resource for ConsoleLogSubscription {}

impl ConsoleLogSubscriptions {
    fn lock(&self) -> MutexGuard<'_, Vec<Weak<LogCollectorSender>>> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub fn subscribe(&self, sender: LogCollectorSender) -> ConsoleLogSubscription {
        let sender = Arc::new(sender);
        self.lock().push(Arc::downgrade(&sender));
        ConsoleLogSubscription {
            sender,
            subscriptions: self.clone(),
        }
    }

    /// Delivers under the lock, so no sender this upgrades outlives it.
    pub(super) fn send(&self, entry: LogEntry) {
        for sender in self.lock().iter().filter_map(Weak::upgrade) {
            sender.send(entry.clone());
        }
    }
}

impl Drop for ConsoleLogSubscription {
    fn drop(&mut self) {
        let own = Arc::downgrade(&self.sender);
        self.subscriptions
            .lock()
            .retain(|sender| !sender.ptr_eq(&own));
        // `self.sender` is now the only strong reference, and nothing can
        // upgrade the removed entry, so the channel closes when it drops.
    }
}

#[cfg(test)]
#[path = "../tests/tracing_layer/subscriptions/mod.rs"]
mod tests;
