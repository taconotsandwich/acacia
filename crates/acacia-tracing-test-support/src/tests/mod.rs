use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

use super::{set_subscriber, with_subscriber};

#[derive(Clone, Default)]
struct EventCount(Arc<AtomicUsize>);

impl EventCount {
    fn get(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
}

impl Subscriber for EventCount {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, _: &Event<'_>) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

#[test]
fn an_event_that_a_thread_without_a_subscriber_reaches_first_is_still_captured() {
    fn log() {
        tracing::info!("reached by both threads");
    }

    let events = EventCount::default();
    with_subscriber(events.clone(), || {
        std::thread::spawn(log).join().unwrap();
        assert_eq!(events.get(), 0, "the other thread's event is not this test's");
        log();
    });
    assert_eq!(events.get(), 1);
}

#[test]
fn a_subscriber_captures_until_its_guard_is_dropped() {
    let events = EventCount::default();
    let guard = set_subscriber(events.clone());
    tracing::info!("while the guard lives");
    drop(guard);
    tracing::info!("after the guard is dropped");
    assert_eq!(events.get(), 1);
}

#[test]
fn with_subscriber_returns_what_the_action_does() {
    assert_eq!(with_subscriber(EventCount::default(), || 7), 7);
}
