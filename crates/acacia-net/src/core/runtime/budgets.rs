use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::RuntimeShared;

pub(super) fn try_reserve_bytes(counter: &AtomicUsize, bytes: usize, capacity: usize) -> bool {
    if bytes == 0 {
        return true;
    }
    let mut current = counter.load(Ordering::Relaxed);
    loop {
        let Some(next) = current.checked_add(bytes) else {
            return false;
        };
        if next > capacity {
            return false;
        }
        match counter.compare_exchange_weak(current, next, Ordering::AcqRel, Ordering::Relaxed) {
            Ok(_) => return true,
            Err(observed) => current = observed,
        }
    }
}

pub(super) fn release_bytes(counter: &AtomicUsize, bytes: usize) {
    if bytes == 0 {
        return;
    }
    let previous = counter.fetch_sub(bytes, Ordering::AcqRel);
    debug_assert!(previous >= bytes, "network byte budget underflow");
}

pub(super) fn reconcile_typed_wire_budget(queue_len: usize, budget: &mut TypedWireBudget, global_bytes: &AtomicUsize) {
    while budget.sizes.len() > queue_len {
        let released = budget.sizes.pop_front().expect("typed budget length was checked");
        budget.bytes -= released;
        release_bytes(global_bytes, released);
    }
    debug_assert_eq!(
        budget.sizes.len(),
        queue_len,
        "typed inbox grew without a matching wire-byte reservation"
    );
}

pub(super) fn sync_all_typed_inbox_budgets(shared: &RuntimeShared) {
    let syncers: Vec<_> = shared
        .inboxes
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .map(|inbox| inbox.sync_budget.clone())
        .collect();
    for sync in syncers {
        sync();
    }
}

pub(super) fn record_typed_inbox_drops(shared: &RuntimeShared, messages: u64, bytes: u64) {
    if messages == 0 {
        return;
    }
    let mut stats = shared.stats.lock().unwrap_or_else(|e| e.into_inner());
    stats.typed_inbox_messages_dropped += messages;
    stats.typed_inbox_bytes_dropped += bytes;
}

#[derive(Default)]
pub(super) struct TypedWireBudget {
    pub(super) sizes: VecDeque<usize>,
    pub(super) bytes: usize,
}

/// Per-message receive queues are bounded by record count. The wire codec's
/// frame-size limit independently bounds each record's byte size.
pub(super) const INBOX_QUEUE_CAPACITY: usize = 1_024;

/// Aggregate encoded payload bytes allowed in queued outbound Send/Broadcast
/// commands. Count-bounded control commands consume zero byte budget.
pub(super) const COMMAND_QUEUE_BYTE_CAPACITY: usize = 64 * 1024 * 1024;

/// Bytes that may wait in each direction of a simulated link, for all its
/// connections together.
pub(super) const LINK_QUEUE_BYTE_CAPACITY: usize = 64 * 1024 * 1024;

/// A typed inbox may retain one protocol-maximum frame; all typed inboxes in a
/// session share a 64 MiB encoded-wire budget.
pub(super) const TYPED_INBOX_BYTE_CAPACITY: usize = crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;
pub(super) const TYPED_INBOX_GLOBAL_BYTE_CAPACITY: usize = 64 * 1024 * 1024;

/// Raw FFI inboxes use the same per-type/global wire-byte policy.
#[cfg(feature = "replication")]
pub(super) const RAW_INBOX_BYTE_CAPACITY: usize = crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;
#[cfg(feature = "replication")]
pub(super) const RAW_INBOX_GLOBAL_BYTE_CAPACITY: usize = 64 * 1024 * 1024;
#[cfg(feature = "replication")]
pub(super) const RAW_INBOX_QUEUE_CAPACITY_PER_PEER: usize = 64;
#[cfg(feature = "replication")]
pub(super) const RAW_INBOX_BYTE_CAPACITY_PER_PEER: usize = RAW_INBOX_BYTE_CAPACITY;

/// Bytes of the raw inboxes that are a peer's own in the budget they all
/// share: what other peers hold never counts against them, so that budget
/// refuses them only at the global capacity. An inbox's own record and byte
/// limits still apply to them.
#[cfg(feature = "replication")]
pub(super) const RAW_INBOX_GUARANTEED_BYTES_PER_PEER: usize = 24 * 1024;

/// Peers whose guaranteed bytes the global capacity sets aside: every
/// connection the QUIC and WebSocket listeners accept at once.
#[cfg(feature = "replication")]
pub(super) const RAW_INBOX_GUARANTEED_PEERS: usize = 1024 + 128;

/// What the global capacity leaves for the bytes peers hold past their
/// guaranteed ones.
#[cfg(feature = "replication")]
pub(super) const RAW_INBOX_BURST_BYTE_CAPACITY: usize =
    RAW_INBOX_GLOBAL_BYTE_CAPACITY - RAW_INBOX_GUARANTEED_PEERS * RAW_INBOX_GUARANTEED_BYTES_PER_PEER;

// A peer takes no more of the burst pool than it leaves free, so a maximum
// payload fits only while the pool is twice what the payload takes of it.
#[cfg(feature = "replication")]
const _: () = assert!(
    2 * (RAW_INBOX_BYTE_CAPACITY_PER_PEER - RAW_INBOX_GUARANTEED_BYTES_PER_PEER) <= RAW_INBOX_BURST_BYTE_CAPACITY
);

#[cfg(all(feature = "replication", feature = "quic", feature = "websocket"))]
const _: () = assert!(
    crate::core::transport::quic::MAX_ACCEPTED_CONNECTIONS + crate::core::transport::websocket::MAX_PEERS
        <= RAW_INBOX_GUARANTEED_PEERS
);

#[cfg(feature = "tap")]
pub(super) const TAP_QUEUE_CAPACITY: usize = 1_024;

#[cfg(feature = "tap")]
pub(super) const TAP_QUEUE_BYTE_CAPACITY: usize = crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;
