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
