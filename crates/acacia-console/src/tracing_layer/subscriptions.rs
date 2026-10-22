use std::sync::{Arc, Mutex, Weak};

use crate::{LogCollectorSender, LogEntry};

/// Destinations that can join an already installed tracing layer.
#[derive(Clone, Default)]
pub struct ConsoleLogSubscriptions(Arc<Mutex<Vec<Weak<LogCollectorSender>>>>);

/// Keeps one destination registered until its owning application is dropped.
pub struct ConsoleLogSubscription {
    _sender: Arc<LogCollectorSender>,
}

impl acacia_core::Resource for ConsoleLogSubscription {}

impl ConsoleLogSubscriptions {
    pub fn subscribe(&self, sender: LogCollectorSender) -> ConsoleLogSubscription {
        let sender = Arc::new(sender);
        self.0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push(Arc::downgrade(&sender));
        ConsoleLogSubscription { _sender: sender }
    }

    pub(super) fn send(&self, entry: LogEntry) {
        let senders = {
            let mut subscriptions = self.0.lock().unwrap_or_else(|error| error.into_inner());
            subscriptions.retain(|sender| sender.strong_count() > 0);
            subscriptions
                .iter()
                .filter_map(Weak::upgrade)
                .collect::<Vec<_>>()
        };
        for sender in senders {
            sender.send(entry.clone());
        }
    }
}

#[cfg(test)]
#[path = "../tests/tracing_layer/subscriptions/mod.rs"]
mod tests;
