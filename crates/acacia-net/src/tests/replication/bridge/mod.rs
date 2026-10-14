use super::*;

fn active_bridge() -> ReplicationBridgeSession {
    let bridge = ReplicationBridgeSession::new();
    bridge.transition(ReplicationBridgeRole::Server, 1).unwrap();
    bridge.connect_peer(ConnectionId(7)).unwrap();
    bridge
}

#[test]
fn role_transition_clears_every_protocol_queue() {
    let bridge = active_bridge();
    bridge.push_inbound(ConnectionId(7), b"in").unwrap();
    bridge
        .enqueue_outbound(ConnectionId(7), b"out".to_vec())
        .unwrap();

    bridge.transition(ReplicationBridgeRole::Client, 2).unwrap();

    let status = bridge.status();
    assert_eq!(status.role, ReplicationBridgeRole::Client);
    assert_eq!(status.generation, 2);
    assert_eq!(status.peer_count, 0);
    assert_eq!(status.inbound_batches, 0);
    assert_eq!(status.outbound_batches, 0);
    assert_eq!(status.queued_bytes, 0);
}

#[test]
fn stale_transition_cannot_restore_old_protocol_state() {
    let bridge = active_bridge();
    assert_eq!(
        bridge.transition(ReplicationBridgeRole::Client, 1),
        Err(ReplicationBridgeError::StaleGeneration)
    );
    assert_eq!(bridge.status().role, ReplicationBridgeRole::Server);
}

#[test]
fn role_transition_clears_disconnect_requests_and_active_lease() {
    let bridge = active_bridge();
    bridge.request_disconnect(ConnectionId(7)).unwrap();
    let stale = bridge.lease_disconnect_request().unwrap().unwrap();

    bridge.transition(ReplicationBridgeRole::Client, 2).unwrap();

    assert_eq!(bridge.lease_disconnect_request().unwrap(), None);
    assert_eq!(
        bridge.complete_disconnect_request(stale.id, true),
        Err(ReplicationBridgeError::DisconnectLeaseMismatch)
    );
    assert!(bridge.connect_peer(ConnectionId(7)).unwrap());
}

#[test]
fn outbound_lease_retries_without_losing_or_reordering_batch() {
    let bridge = active_bridge();
    bridge
        .enqueue_outbound(ConnectionId(7), b"first".to_vec())
        .unwrap();
    bridge
        .enqueue_outbound(ConnectionId(7), b"second".to_vec())
        .unwrap();

    let mut output = [0_u8; 16];
    let first = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
    assert_eq!(&output[..first.payload_len], b"first");
    bridge.complete_outbound(first.id, false).unwrap();

    let retried = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
    assert_eq!(&output[..retried.payload_len], b"first");
    bridge.complete_outbound(retried.id, true).unwrap();

    let second = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
    assert_eq!(&output[..second.payload_len], b"second");
    bridge.complete_outbound(second.id, true).unwrap();
    assert_eq!(bridge.status().queued_bytes, 0);
}

#[test]
fn rejected_peer_does_not_block_another_peers_ordered_queue() {
    let bridge = active_bridge();
    bridge.connect_peer(ConnectionId(8)).unwrap();
    bridge
        .enqueue_outbound(ConnectionId(7), b"a-first".to_vec())
        .unwrap();
    bridge
        .enqueue_outbound(ConnectionId(7), b"a-second".to_vec())
        .unwrap();
    bridge
        .enqueue_outbound(ConnectionId(8), b"b-first".to_vec())
        .unwrap();
    bridge
        .enqueue_outbound(ConnectionId(8), b"b-second".to_vec())
        .unwrap();

    let mut output = [0_u8; 16];
    let a_first = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
    assert_eq!(a_first.peer, ConnectionId(7));
    assert_eq!(&output[..a_first.payload_len], b"a-first");
    bridge.complete_outbound(a_first.id, false).unwrap();

    let b_first = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
    assert_eq!(b_first.peer, ConnectionId(8));
    assert_eq!(&output[..b_first.payload_len], b"b-first");
    bridge.complete_outbound(b_first.id, true).unwrap();

    let a_retry = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
    assert_eq!(a_retry.peer, ConnectionId(7));
    assert_eq!(&output[..a_retry.payload_len], b"a-first");
    bridge.complete_outbound(a_retry.id, false).unwrap();

    let b_second = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
    assert_eq!(b_second.peer, ConnectionId(8));
    assert_eq!(&output[..b_second.payload_len], b"b-second");
    bridge.complete_outbound(b_second.id, true).unwrap();

    let a_final = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
    assert_eq!(a_final.peer, ConnectionId(7));
    assert_eq!(&output[..a_final.payload_len], b"a-first");
    bridge.complete_outbound(a_final.id, true).unwrap();
    let a_second = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
    assert_eq!(a_second.peer, ConnectionId(7));
    assert_eq!(&output[..a_second.payload_len], b"a-second");
    bridge.complete_outbound(a_second.id, true).unwrap();

    assert_eq!(bridge.status().outbound_batches, 0);
    assert_eq!(bridge.status().queued_bytes, 0);
}

#[test]
fn inbound_drain_is_fair_and_preserves_each_peers_order() {
    let bridge = active_bridge();
    bridge.connect_peer(ConnectionId(8)).unwrap();
    bridge.push_inbound(ConnectionId(7), b"a-first").unwrap();
    bridge.push_inbound(ConnectionId(7), b"a-second").unwrap();
    bridge.push_inbound(ConnectionId(8), b"b-first").unwrap();
    bridge.push_inbound(ConnectionId(8), b"b-second").unwrap();

    let drained = bridge.drain_inbound(4);

    assert_eq!(
        drained,
        vec![
            ReplicationBridgeBatch {
                peer: ConnectionId(7),
                payload: b"a-first".to_vec(),
            },
            ReplicationBridgeBatch {
                peer: ConnectionId(8),
                payload: b"b-first".to_vec(),
            },
            ReplicationBridgeBatch {
                peer: ConnectionId(7),
                payload: b"a-second".to_vec(),
            },
            ReplicationBridgeBatch {
                peer: ConnectionId(8),
                payload: b"b-second".to_vec(),
            },
        ]
    );
    assert_eq!(bridge.status().queued_bytes, 0);
}

#[test]
fn saturated_inbound_peer_preserves_capacity_for_another_peer() {
    let bridge = active_bridge();
    bridge.connect_peer(ConnectionId(8)).unwrap();
    for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
        bridge.push_inbound(ConnectionId(7), &[]).unwrap();
    }

    assert_eq!(
        bridge.push_inbound(ConnectionId(7), &[]),
        Err(ReplicationBridgeError::PeerQueueCapacity)
    );
    bridge.push_inbound(ConnectionId(8), b"healthy").unwrap();

    let drained = bridge.drain_inbound(2);
    assert_eq!(drained[0].peer, ConnectionId(7));
    assert_eq!(drained[1].peer, ConnectionId(8));
    assert_eq!(drained[1].payload, b"healthy");
}

#[test]
fn failed_lease_probe_does_not_consume_batch() {
    let bridge = active_bridge();
    bridge
        .enqueue_outbound(ConnectionId(7), b"payload".to_vec())
        .unwrap();

    assert_eq!(
        bridge.lease_outbound_into(&mut [0_u8; 3]),
        Err(ReplicationBridgeError::BufferTooSmall)
    );
    assert_eq!(bridge.next_outbound_len().unwrap(), Some(7));
}

#[test]
fn disconnect_drops_only_that_peers_work_and_active_lease() {
    let bridge = active_bridge();
    bridge.connect_peer(ConnectionId(8)).unwrap();
    bridge
        .enqueue_outbound(ConnectionId(7), b"gone".to_vec())
        .unwrap();
    bridge
        .enqueue_outbound(ConnectionId(8), b"kept".to_vec())
        .unwrap();
    let mut output = [0_u8; 8];
    bridge.lease_outbound_into(&mut output).unwrap().unwrap();

    assert!(bridge.disconnect_peer(ConnectionId(7)));
    assert_eq!(bridge.next_outbound_len().unwrap(), Some(4));
    assert_eq!(bridge.status().queued_bytes, 4);
}

#[test]
fn queues_are_bounded_and_reject_unknown_peers() {
    let bridge = active_bridge();
    assert_eq!(
        bridge.push_inbound(ConnectionId(99), b"payload"),
        Err(ReplicationBridgeError::UnknownPeer)
    );

    let oversized = vec![0_u8; MAX_APPLICATION_PAYLOAD_BYTES + 1];
    assert_eq!(
        bridge.enqueue_outbound(ConnectionId(7), oversized),
        Err(ReplicationBridgeError::PayloadTooLarge)
    );

    for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
        bridge
            .enqueue_outbound(ConnectionId(7), Vec::new())
            .unwrap();
    }
    assert_eq!(
        bridge.enqueue_outbound(ConnectionId(7), Vec::new()),
        Err(ReplicationBridgeError::PeerQueueCapacity)
    );
}

#[test]
fn peer_snapshot_is_deterministic() {
    let bridge = active_bridge();
    bridge.connect_peer(ConnectionId(3)).unwrap();
    bridge.connect_peer(ConnectionId(9)).unwrap();
    assert_eq!(
        bridge.peers(),
        vec![ConnectionId(3), ConnectionId(7), ConnectionId(9)]
    );
}

#[test]
fn terminal_disconnect_request_is_leased_until_transport_accepts_it() {
    let bridge = active_bridge();
    bridge
        .enqueue_outbound(ConnectionId(7), b"queued".to_vec())
        .unwrap();

    assert!(bridge.request_disconnect(ConnectionId(7)).unwrap());
    assert!(bridge.peers().is_empty());
    assert_eq!(bridge.status().queued_bytes, 0);
    assert_eq!(
        bridge.connect_peer(ConnectionId(7)),
        Err(ReplicationBridgeError::DisconnectPending)
    );

    let first = bridge.lease_disconnect_request().unwrap().unwrap();
    assert_ne!(first.id, 0);
    assert_eq!(first.peer, ConnectionId(7));
    assert_eq!(
        bridge.lease_disconnect_request(),
        Err(ReplicationBridgeError::DisconnectLeaseActive)
    );
    bridge.complete_disconnect_request(first.id, false).unwrap();

    let retry = bridge.lease_disconnect_request().unwrap().unwrap();
    assert_eq!(retry, first);
    bridge.complete_disconnect_request(retry.id, true).unwrap();
    assert_eq!(bridge.lease_disconnect_request().unwrap(), None);
    assert!(bridge.connect_peer(ConnectionId(7)).unwrap());
}

#[test]
fn disconnect_and_reconnect_remove_exact_peer_queue_state() {
    let bridge = active_bridge();
    bridge.connect_peer(ConnectionId(8)).unwrap();
    bridge
        .enqueue_outbound(ConnectionId(7), b"old-a".to_vec())
        .unwrap();
    bridge
        .enqueue_outbound(ConnectionId(8), b"kept-b".to_vec())
        .unwrap();

    assert!(bridge.disconnect_peer(ConnectionId(7)));
    assert!(bridge.connect_peer(ConnectionId(7)).unwrap());
    bridge
        .enqueue_outbound(ConnectionId(7), b"new-a".to_vec())
        .unwrap();

    let mut output = [0_u8; 8];
    let b = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
    assert_eq!(b.peer, ConnectionId(8));
    assert_eq!(&output[..b.payload_len], b"kept-b");
    bridge.complete_outbound(b.id, true).unwrap();
    let new_a = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
    assert_eq!(new_a.peer, ConnectionId(7));
    assert_eq!(&output[..new_a.payload_len], b"new-a");
    bridge.complete_outbound(new_a.id, true).unwrap();
    assert_eq!(bridge.status().queued_bytes, 0);
}

#[test]
fn observed_disconnect_cancels_queued_and_active_disconnect_requests() {
    let bridge = active_bridge();
    bridge.request_disconnect(ConnectionId(7)).unwrap();
    let lease = bridge.lease_disconnect_request().unwrap().unwrap();

    assert!(!bridge.disconnect_peer(ConnectionId(7)));
    assert_eq!(
        bridge.complete_disconnect_request(lease.id, true),
        Err(ReplicationBridgeError::DisconnectLeaseMismatch)
    );
    assert_eq!(bridge.lease_disconnect_request().unwrap(), None);
    assert!(bridge.connect_peer(ConnectionId(7)).unwrap());
}

#[test]
fn authenticated_client_identity_is_bound_until_disconnect_or_restart() {
    let bridge = ReplicationBridgeSession::new();
    bridge.transition(ReplicationBridgeRole::Client, 1).unwrap();
    assert_eq!(
        bridge.bind_local_client(None),
        Err(ReplicationBridgeError::InvalidClientIdentity)
    );
    assert_eq!(
        bridge.bind_local_client(Some(ConnectionId(0))),
        Err(ReplicationBridgeError::InvalidClientIdentity)
    );
    bridge.bind_local_client(Some(ConnectionId(41))).unwrap();
    bridge.connect_peer(ConnectionId(1)).unwrap();
    assert_eq!(bridge.status().local_client_id, Some(ConnectionId(41)));
    assert_eq!(
        bridge.bind_local_client(Some(ConnectionId(42))),
        Err(ReplicationBridgeError::InvalidClientIdentity)
    );
    assert_eq!(bridge.status().local_client_id, Some(ConnectionId(41)));
    bridge.request_disconnect(ConnectionId(1)).unwrap();
    assert_eq!(bridge.status().local_client_id, None);
    bridge.transition(ReplicationBridgeRole::Client, 2).unwrap();
    bridge.bind_local_client(Some(ConnectionId(42))).unwrap();
    bridge.connect_peer(ConnectionId(2)).unwrap();
    bridge.disconnect_peer(ConnectionId(2));
    assert_eq!(bridge.status().local_client_id, None);
    bridge.transition(ReplicationBridgeRole::Server, 3).unwrap();
    assert_eq!(
        bridge.bind_local_client(Some(ConnectionId(42))),
        Err(ReplicationBridgeError::InvalidClientIdentity)
    );
    bridge.bind_local_client(None).unwrap();
}
