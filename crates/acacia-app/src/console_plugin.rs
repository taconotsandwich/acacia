use acacia_console::{LogCollectorReceiver, LogStore};
use acacia_ecs::{Phase, Res, ResMut, Resource};

use crate::App;
use crate::plugin::Plugin;

mod capture;
pub use capture::{CollectedLogs, collect_logs_since};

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

#[derive(Default)]
struct LogLoss(u64);
impl Resource for LogLoss {}

/// Plugin that drains the log collector channel into the [`LogStore`] each frame.
pub struct ConsolePlugin;

impl Plugin for ConsolePlugin {
    fn build(&self, app: &mut App) {
        app.add_resource(LogStoreResource(LogStore::new(DEFAULT_LOG_CAPACITY)));
        app.add_resource(LogLoss::default());
        app.add_system(Phase::EarlyUpdate, console_drain);
    }
}

fn console_drain(
    receiver: Option<Res<'_, LogReceiverResource>>,
    mut store: ResMut<'_, LogStoreResource>,
    mut loss: ResMut<'_, LogLoss>,
) {
    let Some(receiver) = receiver else { return };
    let (entries, discarded) = drain_pending(&receiver.0);
    loss.0 = loss.0.saturating_add(discarded);
    for entry in entries {
        store.0.push(entry);
    }
}

fn drain_pending(receiver: &LogCollectorReceiver) -> (Vec<acacia_console::LogEntry>, u64) {
    let mut entries = receiver.drain(DRAIN_BATCH_SIZE);

    // Check for overflow — if the channel still has pending entries after
    // draining the batch, insert a warning so the user knows data was dropped.
    let remaining = receiver.pending_count();
    let mut discarded = 0;
    if remaining > 0 {
        // Bound each temporary allocation while discarding this overflow batch.
        let mut pending = remaining;
        while pending > 0 {
            let drained = receiver.drain(pending.min(DRAIN_BATCH_SIZE)).len();
            if drained == 0 {
                break;
            }
            discarded += drained as u64;
            pending -= drained;
        }
        entries.push(acacia_console::LogEntry {
            id: 0, // The store assigns monotonic IDs on push.
            timestamp_ms: 0.0,
            frame_number: None,
            level: acacia_console::LogLevel::Warning,
            category: "Console".into(),
            message: format!("[Console] Dropped {discarded} entries (overflow)").into(),
            source: acacia_console::LogSource::Engine,
            stack_trace: None,
            context_entity: None,
        });
    }
    (entries, discarded)
}

#[cfg(test)]
#[path = "tests/console_plugin/mod.rs"]
mod tests;
