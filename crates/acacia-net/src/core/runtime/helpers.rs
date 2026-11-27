use std::collections::VecDeque;
#[cfg(feature = "tap")]
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::Ordering;

use crate::core::net::NetEvent;
#[cfg(feature = "tap")]
use crate::core::tap::RawInbound;

use super::RuntimeShared;
#[cfg(feature = "tap")]
use super::budgets::{TAP_QUEUE_BYTE_CAPACITY, TAP_QUEUE_CAPACITY};

/// Push into a fixed-capacity lifecycle queue. On overflow the oldest record
/// is discarded so the newest transport state is retained. Returns whether a
/// record was dropped, allowing an independent observable counter without
/// recursively trying to enqueue an overflow event.
pub(super) fn push_bounded_event(
    queue: &Mutex<VecDeque<NetEvent>>,
    capacity: usize,
    event: NetEvent,
) -> bool {
    debug_assert!(capacity > 0);
    let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
    let dropped = if queue.len() >= capacity {
        queue.pop_front();
        true
    } else {
        false
    };
    queue.push_back(event);
    dropped
}

pub(super) fn reset_session_event_queues(shared: &RuntimeShared) {
    shared
        .event_buffer
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    #[cfg(feature = "script-bridge")]
    shared
        .ffi_event_buffer
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    shared.engine_events_dropped.store(0, Ordering::Relaxed);
    #[cfg(feature = "script-bridge")]
    shared.ffi_events_dropped.store(0, Ordering::Relaxed);
}

pub(super) fn bound_event_detail(mut event: NetEvent) -> NetEvent {
    let detail = match &mut event {
        NetEvent::Disconnected {
            reason: crate::core::error::DisconnectReason::Lost(detail),
            ..
        }
        | NetEvent::Disconnected {
            reason: crate::core::error::DisconnectReason::AuthRejected(detail),
            ..
        }
        | NetEvent::Error { error: detail, .. } => Some(detail),
        NetEvent::Connected { .. }
        | NetEvent::Disconnected {
            reason:
                crate::core::error::DisconnectReason::LocalClose
                | crate::core::error::DisconnectReason::RemoteClose,
            ..
        } => None,
    };
    if let Some(detail) = detail {
        truncate_utf8(detail, crate::core::net::NET_EVENT_DETAIL_CAPACITY);
    }
    event
}

pub(super) fn truncate_utf8(value: &mut String, capacity: usize) {
    if value.len() <= capacity {
        return;
    }
    let mut end = capacity;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    value.truncate(end);
}

#[cfg(feature = "tap")]
pub(super) fn push_bounded_tap(
    shared: &RuntimeShared,
    queue: &Arc<Mutex<VecDeque<RawInbound>>>,
    raw: RawInbound,
) -> (u64, u64) {
    let payload_len = raw.bytes.len();
    let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
    let mut budget = shared.tap_budget.lock().unwrap_or_else(|e| e.into_inner());

    while budget.sizes.len() > queue.len() {
        let consumed = budget.sizes.pop_front().expect("tap ledger length checked");
        budget.bytes -= consumed;
    }
    debug_assert_eq!(budget.sizes.len(), queue.len(), "tap byte ledger drift");

    if payload_len > TAP_QUEUE_BYTE_CAPACITY {
        return (1, payload_len as u64);
    }

    let (mut messages_dropped, mut bytes_dropped) = (0u64, 0u64);
    while queue.len() >= TAP_QUEUE_CAPACITY
        || budget.bytes.saturating_add(payload_len) > TAP_QUEUE_BYTE_CAPACITY
    {
        let Some(_dropped) = queue.pop_front() else {
            break;
        };
        let encoded_bytes = budget
            .sizes
            .pop_front()
            .expect("tap queue and byte ledger drifted");
        budget.bytes -= encoded_bytes;
        messages_dropped += 1;
        bytes_dropped += encoded_bytes as u64;
    }
    queue.push_back(raw);
    budget.sizes.push_back(payload_len);
    budget.bytes += payload_len;
    (messages_dropped, bytes_dropped)
}
