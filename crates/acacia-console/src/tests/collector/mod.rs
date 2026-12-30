use std::{sync::atomic::AtomicUsize, task::Wake};

use super::*;
use crate::entry::{LogEntry, LogLevel, LogSource};

#[derive(Default)]
struct Wakes(AtomicUsize);

impl Wakes {
    fn count(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}

impl Wake for Wakes {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

fn counting_waker() -> (Waker, Arc<Wakes>) {
    let wakes = Arc::new(Wakes::default());
    (Waker::from(wakes.clone()), wakes)
}

fn make_entry(msg: &str) -> LogEntry {
    LogEntry {
        id: 0,
        timestamp_ms: 0.0,
        frame_number: None,
        level: LogLevel::Log,
        category: "Test".into(),
        message: msg.into(),
        source: LogSource::Engine,
        stack_trace: None,
        context_entity: None,
    }
}

#[test]
fn send_and_drain() {
    let (tx, rx) = LogCollector::channel();
    tx.send(make_entry("a"));
    tx.send(make_entry("b"));
    tx.send(make_entry("c"));

    let entries = rx.drain(10);
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].message, "a");
    assert_eq!(entries[2].message, "c");
}

#[test]
fn drain_respects_max() {
    let (tx, rx) = LogCollector::channel();
    for i in 0..100 {
        tx.send(make_entry(&format!("msg {i}")));
    }

    let entries = rx.drain(10);
    assert_eq!(entries.len(), 10);

    // Remaining entries still in channel.
    let rest = rx.drain(1000);
    assert_eq!(rest.len(), 90);
}

#[test]
fn drain_empty_channel() {
    let (_tx, rx) = LogCollector::channel();
    let entries = rx.drain(10);
    assert!(entries.is_empty());
}

#[test]
fn sender_is_clone() {
    let (tx, rx) = LogCollector::channel();
    let tx2 = tx.clone();
    tx.send(make_entry("from tx"));
    tx2.send(make_entry("from tx2"));

    let entries = rx.drain(10);
    assert_eq!(entries.len(), 2);
}

#[test]
fn a_sent_entry_wakes_the_waker_once_until_a_drain() {
    let (tx, rx) = LogCollector::channel();
    let (waker, wakes) = counting_waker();
    rx.set_waker(waker);
    assert_eq!(wakes.count(), 0);
    tx.send(make_entry("a"));
    tx.send(make_entry("b"));
    tx.send(make_entry("c"));
    assert_eq!(wakes.count(), 1);

    assert_eq!(rx.drain(10).len(), 3);
    assert_eq!(wakes.count(), 1);
    tx.send(make_entry("d"));
    assert_eq!(wakes.count(), 2);
}

#[test]
fn a_drain_that_leaves_entries_wakes_the_waker_for_them() {
    let (tx, rx) = LogCollector::channel();
    let (waker, wakes) = counting_waker();
    rx.set_waker(waker);
    for message in ["a", "b", "c", "d"] {
        tx.send(make_entry(message));
    }
    assert_eq!(rx.drain(2).len(), 2);
    assert_eq!(wakes.count(), 2);
    assert_eq!(rx.drain(2).len(), 2);
    assert_eq!(wakes.count(), 2, "a drain that takes every entry wakes no one");
}

#[test]
fn a_waker_set_while_entries_wait_is_woken_for_them() {
    let (tx, rx) = LogCollector::channel();
    let (idle, idle_wakes) = counting_waker();
    rx.set_waker(idle);
    assert_eq!(idle_wakes.count(), 0, "nothing waits in an empty channel");

    tx.send(make_entry("a"));
    assert_eq!(idle_wakes.count(), 1);
    let (later, later_wakes) = counting_waker();
    rx.set_waker(later);
    assert_eq!(later_wakes.count(), 1);

    assert_eq!(rx.drain(10).len(), 1);
    tx.send(make_entry("b"));
    assert_eq!(later_wakes.count(), 2);
    assert_eq!(idle_wakes.count(), 1, "the waker set later replaced the first");
}

#[test]
fn every_clone_of_the_sender_wakes_the_waker() {
    let (tx, rx) = LogCollector::channel();
    let (waker, wakes) = counting_waker();
    rx.set_waker(waker);
    tx.clone().send(make_entry("from a clone"));
    assert_eq!(wakes.count(), 1);
    assert_eq!(rx.drain(10).len(), 1);
    tx.send(make_entry("from the first"));
    assert_eq!(wakes.count(), 2);
}

#[test]
fn an_entry_sent_after_the_receiver_is_gone_wakes_no_one() {
    let (tx, rx) = LogCollector::channel();
    let (waker, wakes) = counting_waker();
    rx.set_waker(waker);
    drop(rx);
    tx.send(make_entry("unheard"));
    assert_eq!(wakes.count(), 0);
}

#[test]
fn suppressed_log_scope_marks_only_current_thread_sends_across_drains() {
    let (tx, rx) = LogCollector::channel();
    tx.send(make_entry("before"));
    {
        let _scope = SuppressedLogScope::enter();
        for index in 0..4 {
            tx.send(make_entry(&format!("suppressed {index}")));
        }
        let other_tx = tx.clone();
        std::thread::spawn(move || {
            other_tx.send(make_entry("other thread"));
        })
        .join()
        .unwrap();
    }
    tx.send(make_entry("after"));

    let mut collected = rx.drain_collected(3);
    collected.extend(rx.drain_collected(10));
    let summary: Vec<(String, bool)> = collected
        .into_iter()
        .map(|item| (item.entry.message.to_string(), item.suppress_event))
        .collect();
    assert_eq!(
        summary,
        [
            ("before".into(), false),
            ("suppressed 0".into(), true),
            ("suppressed 1".into(), true),
            ("suppressed 2".into(), true),
            ("suppressed 3".into(), true),
            ("other thread".into(), false),
            ("after".into(), false),
        ]
    );
}
