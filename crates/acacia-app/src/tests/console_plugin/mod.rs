use acacia_console::{LogCollector, LogEntry, LogLevel, LogSource};

use super::*;

fn make_entry(msg: &str) -> LogEntry {
    LogEntry {
        id: 0,
        timestamp_ms: 0.0,
        frame_number: 0,
        level: LogLevel::Log,
        category: "Test".into(),
        message: msg.into(),
        source: LogSource::Engine,
        stack_trace: None,
        context_entity: None,
    }
}

#[test]
fn drain_transfers_entries_to_store() {
    let (tx, rx) = LogCollector::channel();

    let mut app = App::new();
    app.add_plugin(ConsolePlugin);
    app.add_resource(LogReceiverResource(rx));

    tx.send(make_entry("hello"));
    tx.send(make_entry("world"));

    app.update();

    let store = app.world.resource::<LogStoreResource>();
    assert_eq!(store.0.len(), 2);
}

#[test]
fn drain_noop_without_receiver() {
    let mut app = App::new();
    app.add_plugin(ConsolePlugin);

    // No receiver inserted -- update should not panic.
    app.update();

    let store = app.world.resource::<LogStoreResource>();
    assert!(store.0.is_empty());
}

#[test]
fn independent_log_cursors_include_the_first_entry_without_repeating_it() {
    let (tx, rx) = LogCollector::channel();
    let mut app = App::new();
    app.add_plugin(ConsolePlugin);
    app.add_resource(LogReceiverResource(rx));
    tx.send(make_entry("first"));
    let first = collect_logs_since(&mut app.world, 0);
    assert!(first.complete);
    assert_eq!(first.entries.len(), 1);
    assert_eq!(first.entries[0].id, 0);
    let second_reader = collect_logs_since(&mut app.world, 0);
    assert_eq!(second_reader.entries[0].message, "first");
    tx.send(make_entry("second"));
    let next = collect_logs_since(&mut app.world, first.next_id);
    assert!(next.complete);
    assert_eq!(next.entries.len(), 1);
    assert_eq!(next.entries[0].message, "second");
    assert!(
        collect_logs_since(&mut app.world, next.next_id)
            .entries
            .is_empty()
    );
}

#[test]
fn overflow_cannot_be_mistaken_for_complete_log_evidence() {
    for scheduled in [false, true] {
        let (tx, rx) = LogCollector::channel();
        let mut app = App::new();
        app.add_plugin(ConsolePlugin);
        app.add_resource(LogReceiverResource(rx));
        for _ in 0..DRAIN_BATCH_SIZE {
            tx.send(make_entry("ordinary message"));
        }
        let mut error = make_entry("error at the end of the batch");
        error.level = LogLevel::Error;
        tx.send(error);
        if scheduled {
            app.update();
        }
        let captured = collect_logs_since(&mut app.world, 0);
        assert!(!captured.complete);
        assert!(
            !captured
                .entries
                .iter()
                .any(|entry| entry.level == LogLevel::Error)
        );
        assert!(!collect_logs_since(&mut app.world, captured.next_id).complete);
    }
}

#[test]
fn a_cursor_reports_logs_evicted_or_cleared_before_it_read_them() {
    let mut app = App::new();
    app.add_plugin(ConsolePlugin);
    app.world.resource_mut::<LogStoreResource>().0 = LogStore::new(2);
    for text in ["first", "second", "third"] {
        app.world
            .resource_mut::<LogStoreResource>()
            .0
            .push(make_entry(text));
    }
    let captured = collect_logs_since(&mut app.world, 0);
    assert!(!captured.complete);
    assert_eq!(captured.entries.len(), 2);
    assert!(collect_logs_since(&mut app.world, captured.next_id).complete);
    app.world.resource_mut::<LogStoreResource>().0.clear();
    assert!(!collect_logs_since(&mut app.world, 0).complete);
}
