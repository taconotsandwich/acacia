use super::*;
use crate::core::error::DisconnectReason;
use crate::core::net_serializable::{NetReader, NetWriter};
use crate::core::wire::{NetWire, SealedNetWire};
use crate::engine::NetMessageEngine;
use std::sync::atomic::AtomicUsize;

static DECODE_CALLS: AtomicUsize = AtomicUsize::new(0);

struct DecodeProbe(u8);

impl SealedNetWire for DecodeProbe {}

impl NetWire for DecodeProbe {
    fn encode(&self, w: &mut NetWriter<'_>) -> Result<(), NetError> {
        self.0.encode(w)
    }
    fn decode(r: &mut NetReader<'_>) -> Result<Self, NetError> {
        DECODE_CALLS.fetch_add(1, Ordering::Relaxed);
        u8::decode(r).map(Self)
    }
}

impl NetMessageEngine for DecodeProbe {
    fn type_id() -> MessageTypeId {
        MessageTypeId::from_raw_unchecked(0xDEC0_DE01)
    }

    fn type_name() -> &'static str {
        "DecodeProbe"
    }
}

impl NetMessage for DecodeProbe {}

#[test]
fn lifecycle_detail_is_bounded_on_utf8_boundary_before_queueing() {
    let original = "transport-é".repeat(256);
    let error = bound_event_detail(NetEvent::Error {
        conn: None,
        error: original.clone(),
    });
    let NetEvent::Error { error, .. } = error else {
        unreachable!()
    };
    assert_eq!(error.len(), crate::core::net::NET_EVENT_DETAIL_CAPACITY);
    assert!(original.starts_with(&error));

    let lost = bound_event_detail(NetEvent::Disconnected {
        conn: ConnectionId(1),
        reason: DisconnectReason::Lost(original.clone()),
    });
    let NetEvent::Disconnected {
        reason: DisconnectReason::Lost(lost),
        ..
    } = lost
    else {
        unreachable!()
    };
    assert_eq!(lost.len(), crate::core::net::NET_EVENT_DETAIL_CAPACITY);
    assert!(original.starts_with(&lost));
}

#[test]
fn byte_reservation_rejects_over_budget_without_changing_counter() {
    let counter = AtomicUsize::new(0);
    assert!(try_reserve_bytes(&counter, 48, 64));
    assert!(!try_reserve_bytes(&counter, 17, 64));
    assert_eq!(counter.load(Ordering::Relaxed), 48);
    release_bytes(&counter, 48);
    assert_eq!(counter.load(Ordering::Relaxed), 0);
}

#[test]
fn runtime_shutdown_reports_join_failure_and_caches_result() {
    let (shared, _cmd_rx) = create_shared();
    let join = std::thread::spawn(|| panic!("driver exploded"));
    let owner = RuntimeOwner {
        shared,
        execution: RuntimeExecution::Background(Mutex::new(Some(join))),
        shutdown_result: OnceLock::new(),
        shutdown_failure_observed: AtomicBool::new(false),
    };

    let failure = owner.shutdown().expect_err("shutdown must aggregate failures");

    assert!(
        failure.contains("network driver thread panicked: driver exploded"),
        "{failure}"
    );
    assert_eq!(owner.shutdown(), Err(failure));
}

#[test]
fn shutdown_preserves_in_flight_command_byte_reservation_until_sender_releases_it() {
    let (shared, _cmd_rx) = create_shared();
    assert!(try_reserve_bytes(
        &shared.command_bytes,
        4096,
        COMMAND_QUEUE_BYTE_CAPACITY,
    ));
    let owner = RuntimeOwner {
        shared: shared.clone(),
        execution: RuntimeExecution::Local(Mutex::new(Some(Box::new(|| false)))),
        shutdown_result: OnceLock::new(),
        shutdown_failure_observed: AtomicBool::new(false),
    };

    owner.shutdown().expect("inert runtime shutdown");

    assert_eq!(shared.command_bytes.load(Ordering::Acquire), 4096);
    release_bytes(&shared.command_bytes, 4096);
    assert_eq!(shared.command_bytes.load(Ordering::Acquire), 0);
}

#[test]
fn saturated_background_queue_is_discarded_before_driver_join() {
    let (shared, cmd_rx) = create_shared();
    let handle = NetRuntimeHandle { inner: shared.clone() };
    for index in 0..4096 {
        handle
            .send(NetCommand::Broadcast {
                channel: ChannelKind::ReliableOrdered,
                bytes: Bytes::from(vec![index as u8]),
            })
            .expect("command queue must accept its full bounded capacity");
    }
    assert_eq!(shared.command_bytes.load(Ordering::Acquire), 4096);

    let driver_shared = shared.clone();
    let exited = Arc::new(AtomicBool::new(false));
    let exited_from_driver = exited.clone();
    let join = std::thread::spawn(move || {
        while !driver_shared.shutdown_requested.load(Ordering::Acquire) {
            std::thread::yield_now();
        }
        let mut driver = NetDriver::new(EndpointFactory::new(None, None), cmd_rx, driver_shared);
        while driver.pump() {}
        exited_from_driver.store(true, Ordering::Release);
    });
    let owner = RuntimeOwner {
        shared: shared.clone(),
        execution: RuntimeExecution::Background(Mutex::new(Some(join))),
        shutdown_result: OnceLock::new(),
        shutdown_failure_observed: AtomicBool::new(false),
    };

    owner.shutdown().expect("terminal driver join must succeed");

    assert!(exited.load(Ordering::Acquire));
    assert_eq!(shared.command_bytes.load(Ordering::Acquire), 0);
    assert!(matches!(
        handle.send(NetCommand::Disconnect(ConnectionId(1))),
        Err(NetError::Transport(message)) if message == "network thread is gone"
    ));
}

#[test]
fn outbound_command_byte_pressure_returns_backpressure_and_is_counted() {
    let factory = EndpointFactory::new(None, None);
    let (handle, _owner) = create(factory, true);
    handle
        .inner
        .command_bytes
        .store(COMMAND_QUEUE_BYTE_CAPACITY, Ordering::Relaxed);
    let result = handle.send(NetCommand::Broadcast {
        channel: ChannelKind::ReliableOrdered,
        bytes: Bytes::from_static(b"x"),
    });
    assert!(matches!(result, Err(NetError::Backpressure)));
    let stats = handle.stats();
    assert_eq!(stats.command_backpressure, 1);
    assert_eq!(stats.command_byte_backpressure, 1);
    handle.inner.command_bytes.store(0, Ordering::Relaxed);
}

#[test]
fn engine_event_overflow_is_observable_without_ffi() {
    let factory = EndpointFactory::new(None, None);
    let (handle, owner) = create(factory, true);
    let session = crate::core::net::NetSession::new(handle.clone(), owner);
    handle.inner.engine_events_dropped.store(3, Ordering::Relaxed);
    assert_eq!(session.engine_events_dropped(), 3);
}

#[cfg(feature = "script-bridge")]
#[test]
fn raw_inbox_releases_bytes_on_drain_and_rejects_global_pressure() {
    let budget = Arc::new(RawInboxBudget::default());
    let mut inbox = RawInboxBuffer::new(budget.clone());
    let stored = inbox.push(ConnectionId(1), ChannelKind::ReliableOrdered, &[1, 2, 3, 4]);
    assert!(stored.stored);
    assert_eq!(budget.total_bytes(), 4);
    assert!(inbox.pop_front().is_some());
    assert_eq!(budget.total_bytes(), 0);

    budget
        .total_bytes
        .store(RAW_INBOX_GLOBAL_BYTE_CAPACITY - 1, Ordering::Relaxed);
    let dropped = inbox.push(ConnectionId(2), ChannelKind::ReliableOrdered, &[5, 6]);
    assert!(!dropped.stored);
    assert_eq!(dropped.messages_dropped, 1);
    assert_eq!(dropped.bytes_dropped, 2);
}

#[cfg(feature = "script-bridge")]
#[test]
fn raw_inbox_flood_evicts_only_the_offender_and_drains_fairly() {
    let budget = Arc::new(RawInboxBudget::default());
    let mut inbox = RawInboxBuffer::new(budget);
    let offender = ConnectionId(1);
    let healthy = ConnectionId(2);
    for value in 0..RAW_INBOX_QUEUE_CAPACITY_PER_PEER {
        assert!(
            inbox
                .push(offender, ChannelKind::ReliableOrdered, &[value as u8])
                .stored
        );
    }
    assert!(inbox.push(healthy, ChannelKind::ReliableOrdered, b"healthy").stored);

    let overflow = inbox.push(offender, ChannelKind::ReliableOrdered, b"newest");

    assert!(overflow.stored);
    assert_eq!(overflow.messages_dropped, 1);
    assert_eq!(inbox.len(), RAW_INBOX_QUEUE_CAPACITY_PER_PEER + 1);
    let first = inbox.pop_front().unwrap();
    let second = inbox.pop_front().unwrap();
    assert_eq!(first.0, offender);
    assert_eq!(second.0, healthy);
    assert_eq!(second.2, b"healthy");
}

#[cfg(feature = "script-bridge")]
#[test]
fn raw_inbox_retains_both_payloads_at_the_peer_byte_limit() {
    let budget = Arc::new(RawInboxBudget::default());
    let mut inbox = RawInboxBuffer::new(budget.clone());
    let peer = ConnectionId(1);
    let channel = ChannelKind::ReliableOrdered;
    let remainder = vec![2; RAW_INBOX_BYTE_CAPACITY_PER_PEER - 1];

    assert!(inbox.push(peer, channel, &[1]).stored);
    let at_limit = inbox.push(peer, channel, &remainder);
    assert!(at_limit.stored);
    assert_eq!(at_limit.messages_dropped, 0);
    assert_eq!(budget.total_bytes(), RAW_INBOX_BYTE_CAPACITY_PER_PEER);
    assert_eq!(inbox.len(), 2);
}

#[cfg(feature = "script-bridge")]
#[test]
fn raw_inbox_peer_byte_limit_is_shared_across_message_types() {
    let budget = Arc::new(RawInboxBudget::default());
    let mut first_type = RawInboxBuffer::new(budget.clone());
    let mut second_type = RawInboxBuffer::new(budget.clone());
    let mut third_type = RawInboxBuffer::new(budget.clone());
    let offender = ConnectionId(1);
    let healthy = ConnectionId(2);
    let half_capacity = vec![0; RAW_INBOX_BYTE_CAPACITY_PER_PEER / 2];

    assert!(
        first_type
            .push(offender, ChannelKind::ReliableOrdered, &half_capacity)
            .stored
    );
    assert!(
        second_type
            .push(offender, ChannelKind::ReliableOrdered, &half_capacity)
            .stored
    );

    let offender_overflow = third_type.push(offender, ChannelKind::ReliableOrdered, b"overflow");
    assert!(!offender_overflow.stored);
    assert_eq!(offender_overflow.messages_dropped, 1);
    assert!(
        third_type
            .push(healthy, ChannelKind::ReliableOrdered, b"healthy")
            .stored
    );

    assert!(first_type.pop_front().is_some());
    assert!(
        third_type
            .push(offender, ChannelKind::ReliableOrdered, b"recovered")
            .stored
    );

    drop(first_type);
    drop(second_type);
    drop(third_type);
    assert_eq!(budget.total_bytes(), 0);
}

#[test]
fn typed_decode_is_skipped_when_global_wire_budget_is_full() {
    assert_eq!(
        TYPED_INBOX_BYTE_CAPACITY,
        crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES
    );
    let factory = EndpointFactory::new(None, None);
    let (handle, _owner) = create(factory, true);
    let queue = Arc::new(Mutex::new(VecDeque::new()));
    handle.attach_inbox::<DecodeProbe>(queue);
    handle
        .inner
        .typed_inbox_bytes
        .store(TYPED_INBOX_GLOBAL_BYTE_CAPACITY, Ordering::Relaxed);

    DECODE_CALLS.store(0, Ordering::Relaxed);
    let payload = crate::core::wire::encode(&DecodeProbe(9)).unwrap();
    let header = FrameHeader {
        flags: 0,
        channel: ChannelKind::ReliableOrdered,
        type_id: DecodeProbe::type_id(),
        payload_len: payload.len() as u32,
    };
    let decoder = handle
        .inner
        .decoders
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&DecodeProbe::type_id())
        .cloned()
        .unwrap();
    assert!(matches!(
        decoder(ConnectionId(1), ChannelKind::ReliableOrdered, &header, &payload,),
        DecodeOutcome::Dropped
    ));
    assert_eq!(DECODE_CALLS.load(Ordering::Relaxed), 0);
    let stats = handle.stats();
    assert_eq!(stats.typed_inbox_messages_dropped, 1);
    assert_eq!(stats.typed_inbox_bytes_dropped, payload.len() as u64);
}

#[cfg(feature = "tap")]
#[test]
fn tap_byte_budget_drops_oldest_and_reports_encoded_bytes() {
    let factory = EndpointFactory::new(None, None);
    let (handle, _owner) = create(factory, true);
    let queue = Arc::new(Mutex::new(VecDeque::new()));
    let full = RawInbound {
        from: ConnectionId(1),
        type_id: MessageTypeId::from_raw_unchecked(1),
        channel: ChannelKind::ReliableOrdered,
        bytes: Bytes::from(vec![0u8; TAP_QUEUE_BYTE_CAPACITY]),
    };
    assert_eq!(push_bounded_tap(&handle.inner, &queue, full), (0, 0));

    let newest = RawInbound {
        from: ConnectionId(2),
        type_id: MessageTypeId::from_raw_unchecked(2),
        channel: ChannelKind::ReliableOrdered,
        bytes: Bytes::from_static(b"x"),
    };
    assert_eq!(
        push_bounded_tap(&handle.inner, &queue, newest),
        (1, TAP_QUEUE_BYTE_CAPACITY as u64)
    );
    let queue = queue.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(queue.len(), 1);
    assert_eq!(queue.front().unwrap().from, ConnectionId(2));
}

#[cfg(feature = "script-bridge")]
#[test]
fn reliable_protocol_inbox_retains_existing_records_until_overflow_disconnect() {
    let budget = Arc::new(RawInboxBudget::default());
    let mut inbox = RawInboxBuffer::new(budget.clone());
    inbox.lossless = true;
    let peer = ConnectionId(1);
    for value in 0..RAW_INBOX_QUEUE_CAPACITY_PER_PEER {
        assert!(
            inbox
                .push(peer, ChannelKind::ReliableOrdered, &(value as u64).to_le_bytes())
                .stored
        );
    }
    let overflow = inbox.push(peer, ChannelKind::ReliableOrdered, b"overflow");
    assert!(!overflow.stored);
    assert_eq!(overflow.messages_dropped, 1);
    assert_eq!(overflow.disconnect, [peer]);
    for value in 0..RAW_INBOX_QUEUE_CAPACITY_PER_PEER {
        assert_eq!(inbox.pop_front().unwrap().2, (value as u64).to_le_bytes());
    }
    assert_eq!(budget.total_bytes(), 0);
}

#[cfg(feature = "script-bridge")]
fn inbox_filled_by_one_peer(lossless: bool) -> (Arc<RawInboxBudget>, RawInboxBuffer, ConnectionId) {
    let budget = Arc::new(RawInboxBudget::default());
    let mut inbox = RawInboxBuffer::new(budget.clone());
    inbox.lossless = lossless;
    let offender = ConnectionId(1);
    let half = vec![0_u8; RAW_INBOX_BYTE_CAPACITY_PER_PEER / 2];
    for _ in 0..2 {
        assert!(inbox.push(offender, ChannelKind::ReliableOrdered, &half).stored);
    }
    (budget, inbox, offender)
}

#[cfg(feature = "script-bridge")]
#[test]
fn a_peer_that_fills_the_inbox_bytes_loses_its_oldest_record_to_a_quiet_peer() {
    let (_budget, mut inbox, offender) = inbox_filled_by_one_peer(false);
    let quiet = ConnectionId(2);

    let pushed = inbox.push(quiet, ChannelKind::ReliableOrdered, b"quiet");

    assert!(pushed.stored, "the quiet peer's record was refused");
    assert_eq!(pushed.messages_dropped, 1);
    assert_eq!(pushed.bytes_dropped, (RAW_INBOX_BYTE_CAPACITY_PER_PEER / 2) as u64);
    assert!(pushed.disconnect.is_empty());
    let senders: Vec<ConnectionId> = std::iter::from_fn(|| inbox.pop_front().map(|entry| entry.0)).collect();
    assert_eq!(senders, [offender, quiet]);
}

#[cfg(feature = "script-bridge")]
#[test]
fn a_lossless_inbox_disconnects_the_peer_that_filled_it_and_keeps_the_quiet_one() {
    let (budget, mut inbox, offender) = inbox_filled_by_one_peer(true);
    let quiet = ConnectionId(2);

    let pushed = inbox.push(quiet, ChannelKind::ReliableOrdered, b"quiet");

    assert!(pushed.stored, "the quiet peer's record was refused");
    assert_eq!(pushed.disconnect, [offender]);
    assert_eq!(pushed.messages_dropped, 2);
    let entry = inbox.pop_front().expect("the quiet peer's record is queued");
    assert_eq!((entry.0, entry.2.as_slice()), (quiet, &b"quiet"[..]));
    assert!(inbox.pop_front().is_none(), "a record of the disconnected peer stayed");
    assert_eq!(budget.total_bytes(), 0);
}

#[cfg(feature = "script-bridge")]
#[test]
fn a_full_record_count_takes_the_oldest_record_of_the_lowest_of_the_largest_holders() {
    let budget = Arc::new(RawInboxBudget::default());
    let mut inbox = RawInboxBuffer::new(budget);
    let holders = INBOX_QUEUE_CAPACITY / RAW_INBOX_QUEUE_CAPACITY_PER_PEER;
    for peer in (1..=holders as u64).rev() {
        for _ in 0..RAW_INBOX_QUEUE_CAPACITY_PER_PEER {
            assert!(
                inbox
                    .push(ConnectionId(peer), ChannelKind::ReliableOrdered, &[0])
                    .stored
            );
        }
    }
    let newcomer = ConnectionId(holders as u64 + 1);

    let pushed = inbox.push(newcomer, ChannelKind::ReliableOrdered, b"new");

    assert!(pushed.stored, "a peer with no records was refused");
    assert_eq!(pushed.messages_dropped, 1);
    let mut held = std::collections::HashMap::new();
    while let Some((peer, _, _)) = inbox.pop_front() {
        *held.entry(peer).or_insert(0) += 1;
    }
    assert_eq!(held[&ConnectionId(1)], RAW_INBOX_QUEUE_CAPACITY_PER_PEER - 1);
    assert_eq!(held[&ConnectionId(holders as u64)], RAW_INBOX_QUEUE_CAPACITY_PER_PEER);
    assert_eq!(held[&newcomer], 1);
}

/// What a peer that holds a maximum payload takes of the burst pool.
#[cfg(feature = "script-bridge")]
const LARGEST_BURST: usize = RAW_INBOX_BYTE_CAPACITY_PER_PEER - RAW_INBOX_GUARANTEED_BYTES_PER_PEER;

/// A lossless inbox on `budget`, as a message type of its own has.
#[cfg(feature = "script-bridge")]
fn lossless_inbox(budget: &Arc<RawInboxBudget>) -> RawInboxBuffer {
    let mut inbox = RawInboxBuffer::new(budget.clone());
    inbox.lossless = true;
    inbox
}

#[cfg(feature = "script-bridge")]
#[test]
fn peers_that_fill_the_raw_inboxes_leave_a_quiet_peer_its_guaranteed_bytes() {
    let budget = Arc::new(RawInboxBudget::default());
    let largest = vec![0_u8; RAW_INBOX_BYTE_CAPACITY_PER_PEER];
    // One inbox holds one maximum payload, so each flooding peer fills the
    // inbox of another message type; between them they send all the global
    // capacity holds.
    let flooding_peers = (RAW_INBOX_GLOBAL_BYTE_CAPACITY / RAW_INBOX_BYTE_CAPACITY_PER_PEER) as u64;
    let _flooded: Vec<RawInboxBuffer> = (1..=flooding_peers)
        .map(|peer| {
            let mut inbox = lossless_inbox(&budget);
            inbox.push(ConnectionId(peer), ChannelKind::ReliableOrdered, &largest);
            inbox
        })
        .collect();
    let quiet = ConnectionId(flooding_peers + 1);
    let mut inbox = lossless_inbox(&budget);

    let pushed = inbox.push(
        quiet,
        ChannelKind::ReliableOrdered,
        &vec![7; RAW_INBOX_GUARANTEED_BYTES_PER_PEER],
    );

    assert!(pushed.stored, "the quiet peer's record was refused");
    assert!(pushed.disconnect.is_empty(), "the quiet peer was disconnected");
}

#[cfg(feature = "script-bridge")]
#[test]
fn a_peer_takes_no_more_of_the_burst_pool_than_it_leaves_free() {
    let budget = Arc::new(RawInboxBudget::default());
    let (first, second) = (ConnectionId(1), ConnectionId(2));
    let mut first_type = RawInboxBuffer::new(budget.clone());
    let mut second_type = RawInboxBuffer::new(budget.clone());
    let mut third_type = RawInboxBuffer::new(budget.clone());
    let largest = vec![0_u8; RAW_INBOX_BYTE_CAPACITY_PER_PEER];
    assert!(first_type.push(first, ChannelKind::ReliableOrdered, &largest).stored);

    // Half of what the first peer left of the pool is as much as the second
    // can take and still leave as much free.
    let fair = (RAW_INBOX_BURST_BYTE_CAPACITY - LARGEST_BURST) / 2;
    let within = vec![0_u8; RAW_INBOX_GUARANTEED_BYTES_PER_PEER + fair];
    assert!(second_type.push(second, ChannelKind::ReliableOrdered, &within).stored);
    let over = third_type.push(second, ChannelKind::ReliableOrdered, &[0]);
    assert!(!over.stored, "the second peer took more of the pool than it left free");
    assert_eq!(over.messages_dropped, 1);

    // What the first peer held of the pool is free again once it is drained.
    assert!(first_type.pop_front().is_some());
    assert!(third_type.push(second, ChannelKind::ReliableOrdered, &[0]).stored);

    drop(first_type);
    drop(second_type);
    drop(third_type);
    assert_eq!(budget.total_bytes(), 0);
}

#[cfg(feature = "script-bridge")]
#[test]
fn every_peer_the_listeners_accept_holds_its_guaranteed_bytes_and_one_a_maximum_payload() {
    let budget = Arc::new(RawInboxBudget::default());
    let own = vec![0_u8; RAW_INBOX_GUARANTEED_BYTES_PER_PEER];
    // One inbox holds a maximum payload of bytes in all, so the peers'
    // records are spread over as many message types as hold them.
    let peers_per_inbox = RAW_INBOX_BYTE_CAPACITY_PER_PEER / RAW_INBOX_GUARANTEED_BYTES_PER_PEER;
    let peers: Vec<u64> = (1..=RAW_INBOX_GUARANTEED_PEERS as u64).collect();
    let mut inboxes = Vec::new();
    for group in peers.chunks(peers_per_inbox) {
        let mut inbox = lossless_inbox(&budget);
        for &peer in group {
            let pushed = inbox.push(ConnectionId(peer), ChannelKind::ReliableOrdered, &own);
            assert!(pushed.stored, "peer {peer} was refused its guaranteed bytes");
            assert!(
                pushed.disconnect.is_empty(),
                "peer {peer} made {:?} give way",
                pushed.disconnect
            );
        }
        inboxes.push(inbox);
    }
    assert_eq!(
        budget.total_bytes(),
        RAW_INBOX_GUARANTEED_PEERS * RAW_INBOX_GUARANTEED_BYTES_PER_PEER
    );

    let rest = vec![0_u8; LARGEST_BURST];
    let mut inbox = lossless_inbox(&budget);
    let pushed = inbox.push(ConnectionId(1), ChannelKind::ReliableOrdered, &rest);
    assert!(pushed.stored, "the pool had no room for the rest of a maximum payload");
    assert!(pushed.disconnect.is_empty());
}
