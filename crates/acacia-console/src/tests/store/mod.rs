use super::*;
use crate::entry::{LogLevel, LogSource};

fn make_entry(level: LogLevel, msg: &str) -> LogEntry {
    LogEntry {
        id: 0,
        timestamp_ms: 0.0,
        frame_number: None,
        level,
        category: "Test".into(),
        message: msg.into(),
        source: LogSource::Engine,
        stack_trace: None,
        context_entity: None,
    }
}

#[test]
fn capacity_invariant() {
    let mut store = LogStore::new(5);
    for i in 0..10 {
        store.push(make_entry(LogLevel::Log, &format!("msg {i}")));
    }
    assert_eq!(store.len(), 5);
    assert!(store.len() <= store.capacity());
}

#[test]
fn eviction_updates_counts() {
    let mut store = LogStore::new(3);
    store.push(make_entry(LogLevel::Error, "e1"));
    store.push(make_entry(LogLevel::Error, "e2"));
    store.push(make_entry(LogLevel::Warning, "w1"));
    assert_eq!(store.counts().error, 2);
    assert_eq!(store.counts().warning, 1);

    // Push a Log entry, evicting the first Error.
    store.push(make_entry(LogLevel::Log, "l1"));
    assert_eq!(store.len(), 3);
    assert_eq!(store.counts().error, 1);
    assert_eq!(store.counts().log, 1);
}

#[test]
fn entries_since() {
    let mut store = LogStore::new(100);
    store.push(make_entry(LogLevel::Log, "a"));
    store.push(make_entry(LogLevel::Log, "b"));
    store.push(make_entry(LogLevel::Log, "c"));

    let since = store.entries_since(0);
    assert_eq!(since.len(), 2);
    assert_eq!(since[0].message, "b");
    assert_eq!(since[1].message, "c");
}

#[test]
fn clear_resets_counts_not_ids() {
    let mut store = LogStore::new(100);
    store.push(make_entry(LogLevel::Error, "e"));
    store.push(make_entry(LogLevel::Warning, "w"));
    let id_before = store.next_id();

    store.clear();
    assert!(store.is_empty());
    assert_eq!(store.counts().error, 0);
    assert_eq!(store.counts().warning, 0);
    assert_eq!(store.next_id(), id_before);
}

#[test]
fn get_by_id() {
    let mut store = LogStore::new(100);
    let id0 = store.push(make_entry(LogLevel::Log, "first"));
    let id1 = store.push(make_entry(LogLevel::Log, "second"));

    assert_eq!(store.get(id0).unwrap().message, "first");
    assert_eq!(store.get(id1).unwrap().message, "second");
    assert!(store.get(999).is_none());
}

#[test]
fn get_by_id_after_eviction() {
    let mut store = LogStore::new(2);
    let id0 = store.push(make_entry(LogLevel::Log, "a"));
    store.push(make_entry(LogLevel::Log, "b"));
    store.push(make_entry(LogLevel::Log, "c"));

    // id0 was evicted
    assert!(store.get(id0).is_none());
}

#[test]
fn collapse_dedup() {
    let mut store = LogStore::new(100);
    store.set_collapse_enabled(true);

    store.push(make_entry(LogLevel::Log, "hello"));
    store.push(make_entry(LogLevel::Log, "hello"));
    store.push(make_entry(LogLevel::Log, "hello"));

    // All entries are still stored individually.
    assert_eq!(store.len(), 3);

    // But collapse count tracks duplicates.
    let last = store.entries_since(0).last().copied().unwrap();
    assert_eq!(store.collapse_count(last), 3);
}

#[test]
fn id_monotonicity() {
    let mut store = LogStore::new(100);
    let mut prev_id = None;
    for i in 0..50 {
        let id = store.push(make_entry(LogLevel::Log, &format!("msg {i}")));
        if let Some(prev) = prev_id {
            assert!(id > prev, "IDs must be monotonically increasing");
        }
        prev_id = Some(id);
    }
}
