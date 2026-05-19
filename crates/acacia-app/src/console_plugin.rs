use acacia_console::{LogCollectorReceiver, LogStore};
use acacia_ecs::{Phase, Res, ResMut, Resource};

use crate::plugin::Plugin;
use crate::App;

/// Default capacity for the log store ring buffer.
const DEFAULT_LOG_CAPACITY: usize = 10_000;

/// Default maximum entries to drain per frame.
const DRAIN_BATCH_SIZE: usize = 512;

/// Resource wrapper around [`LogCollectorReceiver`].
pub struct LogReceiverResource(pub LogCollectorReceiver);
impl Resource for LogReceiverResource {}

/// Resource wrapper around [`LogStore`].
pub struct LogStoreResource(pub LogStore);
impl Resource for LogStoreResource {}

/// Plugin that drains the log collector channel into the [`LogStore`] each frame.
pub struct ConsolePlugin;

impl Plugin for ConsolePlugin {
    fn build(&self, app: &mut App) {
        app.add_resource(LogStoreResource(LogStore::new(DEFAULT_LOG_CAPACITY)));
        app.add_system(Phase::EarlyUpdate, console_drain);
    }
}

fn console_drain(
    receiver: Option<Res<'_, LogReceiverResource>>,
    mut store: ResMut<'_, LogStoreResource>,
) {
    let Some(receiver) = receiver else { return };
    let entries = receiver.0.drain(DRAIN_BATCH_SIZE);
    if entries.is_empty() {
        return;
    }
    for entry in entries {
        store.0.push(entry);
    }

    // Check for overflow — if the channel still has pending entries after
    // draining the batch, insert a warning so the user knows data was dropped.
    let remaining = receiver.0.pending_count();
    if remaining > 0 {
        // Drain and discard the excess to prevent unbounded growth.
        let _ = receiver.0.drain(remaining);
        store.0.push(acacia_console::LogEntry {
            id: 0, // The store assigns monotonic IDs on push.
            timestamp_ms: 0.0,
            frame_number: 0,
            level: acacia_console::LogLevel::Warning,
            category: "Console".into(),
            message: format!("[Console] Dropped {remaining} entries (overflow)").into(),
            source: acacia_console::LogSource::Engine,
            stack_trace: None,
            context_entity: None,
        });
    }
}

#[cfg(test)]
mod tests {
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
}
