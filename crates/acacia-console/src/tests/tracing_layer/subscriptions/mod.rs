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
