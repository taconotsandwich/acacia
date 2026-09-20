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
mod tests {
    use super::*;
    use crate::{ConsoleTracingLayer, LogCollector};
    use tracing_subscriber::layer::SubscriberExt;

    #[test]
    fn late_subscriptions_capture_until_their_owner_is_dropped() {
        let subscriptions = ConsoleLogSubscriptions::default();
        let subscriber = tracing_subscriber::registry()
            .with(ConsoleTracingLayer::subscribed(subscriptions.clone()));
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(target: "acacia_test", "before subscribing");
            let (sender, receiver) = LogCollector::channel();
            let guard = subscriptions.subscribe(sender);
            let (second_sender, second_receiver) = LogCollector::channel();
            let second_guard = subscriptions.subscribe(second_sender);
            tracing::warn!(target: "acacia_test", "both applications");
            assert_eq!(receiver.drain(10)[0].message, "both applications");
            assert_eq!(second_receiver.drain(10)[0].message, "both applications");
            drop(guard);
            tracing::error!(target: "acacia_test", "remaining application");
            assert!(receiver.is_disconnected());
            assert_eq!(
                second_receiver.drain(10)[0].message,
                "remaining application"
            );
            drop(second_guard);
            assert!(second_receiver.is_disconnected());
        });
    }
}
