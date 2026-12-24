use acacia_console::LogEntry;
use acacia_ecs::World;

use super::{LogLoss, LogReceiverResource, LogStoreResource, drain_pending};

pub struct CollectedLogs {
    pub next_id: u64,
    pub entries: Vec<LogEntry>,
    /// False if the console discarded entries or this cursor missed retained logs.
    pub complete: bool,
}

/// Flush pending entries and collect from a consumer's next unread ID.
/// Each consumer owns its cursor; reading does not remove retained entries.
pub fn collect_logs_since(world: &mut World, next_id: u64) -> CollectedLogs {
    if world.get_resource::<LogStoreResource>().is_none() {
        return CollectedLogs {
            next_id,
            entries: Vec::new(),
            complete: false,
        };
    }
    let (pending, discarded) = world
        .get_resource::<LogReceiverResource>()
        .map(|receiver| drain_pending(&receiver.0))
        .unwrap_or_default();
    if world.get_resource::<LogLoss>().is_none() {
        world.insert_resource(LogLoss::default());
    }
    let mut loss = world.resource_mut::<LogLoss>();
    loss.0 = loss.0.saturating_add(discarded);
    let complete = loss.0 == 0;
    let mut store = world.resource_mut::<LogStoreResource>();
    for entry in pending {
        store.0.push(entry);
    }
    let first_available = store.0.next_id().saturating_sub(store.0.len() as u64);
    let first = store.0.get(0).filter(|_| next_id == 0);
    let entries = first
        .into_iter()
        .chain(store.0.entries_since(next_id.saturating_sub(1)))
        .cloned()
        .collect();
    CollectedLogs {
        next_id: next_id.max(store.0.next_id()),
        entries,
        complete: complete && next_id >= first_available,
    }
}
