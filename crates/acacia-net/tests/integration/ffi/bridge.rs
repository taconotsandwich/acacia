use super::*;

#[test]
fn authenticated_abi_marker_is_locked() {
    assert_eq!(ffi::acacia_net_authenticated_abi_v1(), 0x4143_4E31);
}

#[test]
fn ecs_ir_bridge_ffi_preserves_outbound_until_transport_accepts_it() {
    let fabric = LoopbackFabric::new();
    let mut app = boot_app(16_001, &fabric);
    enter_world(&mut app.world, |scope| {
        assert_ne!(ffi::acacia_net_ecs_ir_message_type_id(), 0);
        assert_eq!(ffi::acacia_net_ecs_ir_set_session(2), StatusCode::Ok as u32);
        assert_eq!(
            ffi::acacia_net_ecs_ir_peer_connected(7, 0),
            StatusCode::Ok as u32
        );
        scope.with_mut(|world| {
            world
                .resource::<ReplicationBridgeSession>()
                .enqueue_outbound(ConnectionId(7), b"ecs-ir".to_vec())
                .unwrap();
        });

        let mut next_len = 0;
        assert_eq!(
            call_ecs_ir_outbound_next_len(&mut next_len),
            StatusCode::Ok as u32
        );
        assert_eq!(next_len, 6);

        let mut bytes = [0_u8; 6];
        let mut lease = FfiReplicationBridgeLease::default();
        assert_eq!(
            call_ecs_ir_outbound_lease(&mut lease, &mut bytes),
            StatusCode::Ok as u32
        );
        assert_eq!(lease.peer, 7);
        assert_eq!(lease.payload_len, 6);
        assert_eq!(&bytes, b"ecs-ir");

        assert_eq!(
            ffi::acacia_net_ecs_ir_outbound_complete(lease.lease_id, 0),
            StatusCode::Ok as u32
        );
        assert_eq!(
            call_ecs_ir_outbound_next_len(&mut next_len),
            StatusCode::Ok as u32
        );
        assert_eq!(next_len, 6);
    })
    .expect("no world is bound");
    app.shutdown().expect("network app shutdown");
}

#[test]
fn ecs_ir_bridge_ffi_routes_bounded_inbound_to_the_world() {
    let fabric = LoopbackFabric::new();
    let mut app = boot_app(16_002, &fabric);
    enter_world(&mut app.world, |scope| {
        assert_eq!(ffi::acacia_net_ecs_ir_set_session(1), StatusCode::Ok as u32);
        assert_eq!(
            ffi::acacia_net_ecs_ir_peer_connected(9, 41),
            StatusCode::Ok as u32
        );

        let bytes = b"snapshot";
        assert_eq!(call_ecs_ir_push_inbound(9, bytes), StatusCode::Ok as u32);
        let inbound = scope.with_mut(|world| {
            world
                .resource::<ReplicationBridgeSession>()
                .drain_inbound(1)
        });
        assert_eq!(inbound.len(), 1);
        assert_eq!(inbound[0].peer, ConnectionId(9));
        assert_eq!(inbound[0].payload, bytes);
    })
    .expect("no world is bound");
    app.shutdown().expect("network app shutdown");
}

#[test]
fn ecs_ir_bridge_ffi_contains_a_saturated_inbound_peer() {
    let fabric = LoopbackFabric::new();
    let mut app = boot_app(16_005, &fabric);
    enter_world(&mut app.world, |scope| {
        assert_eq!(ffi::acacia_net_ecs_ir_set_session(2), StatusCode::Ok as u32);
        assert_eq!(
            ffi::acacia_net_ecs_ir_peer_connected(7, 0),
            StatusCode::Ok as u32
        );
        assert_eq!(
            ffi::acacia_net_ecs_ir_peer_connected(8, 0),
            StatusCode::Ok as u32
        );
        for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
            assert_eq!(call_ecs_ir_push_inbound(7, &[]), StatusCode::Ok as u32);
        }

        assert_eq!(call_ecs_ir_push_inbound(7, &[]), StatusCode::Ok as u32);
        assert_eq!(
            call_ecs_ir_push_inbound(8, b"healthy"),
            StatusCode::Ok as u32
        );

        scope.with_mut(|world| {
            let bridge = world.resource::<ReplicationBridgeSession>();
            assert_eq!(bridge.peers(), vec![ConnectionId(8)]);
            let inbound = bridge.drain_inbound(2);
            assert_eq!(inbound.len(), 1);
            assert_eq!(inbound[0].peer, ConnectionId(8));
            assert_eq!(inbound[0].payload, b"healthy");
            let disconnect = bridge
                .lease_disconnect_request()
                .unwrap()
                .expect("saturated peer did not retain a terminal disconnect");
            assert_eq!(disconnect.peer, ConnectionId(7));
        });
    })
    .expect("no world is bound");
    app.shutdown().expect("network app shutdown");
}

#[test]
fn ecs_ir_bridge_ffi_retries_terminal_disconnect_until_transport_accepts_it() {
    let fabric = LoopbackFabric::new();
    let mut app = boot_app(16_003, &fabric);
    enter_world(&mut app.world, |scope| {
        assert_eq!(ffi::acacia_net_ecs_ir_set_session(2), StatusCode::Ok as u32);
        assert_eq!(
            ffi::acacia_net_ecs_ir_peer_connected(11, 0),
            StatusCode::Ok as u32
        );
        scope.with_mut(|world| {
            world
                .resource::<ReplicationBridgeSession>()
                .request_disconnect(ConnectionId(11))
                .unwrap();
        });

        let mut lease = FfiReplicationBridgeDisconnectLease::default();
        assert_eq!(
            call_ecs_ir_disconnect_lease(&mut lease),
            StatusCode::Ok as u32
        );
        assert_ne!(lease.request_id, 0);
        assert_eq!(lease.peer, 11);
        assert_eq!(
            ffi::acacia_net_ecs_ir_disconnect_complete(lease.request_id, 0),
            StatusCode::Ok as u32
        );
        let first_request_id = lease.request_id;
        lease = FfiReplicationBridgeDisconnectLease::default();
        assert_eq!(
            call_ecs_ir_disconnect_lease(&mut lease),
            StatusCode::Ok as u32
        );
        assert_eq!(lease.request_id, first_request_id);
        assert_eq!(lease.peer, 11);
        assert_eq!(
            ffi::acacia_net_ecs_ir_disconnect_complete(lease.request_id, 1),
            StatusCode::Ok as u32
        );
        lease = FfiReplicationBridgeDisconnectLease {
            request_id: u64::MAX,
            peer: u64::MAX,
        };
        assert_eq!(
            call_ecs_ir_disconnect_lease(&mut lease),
            StatusCode::Ok as u32
        );
        assert_eq!(lease, FfiReplicationBridgeDisconnectLease::default());
    })
    .expect("no world is bound");
    app.shutdown().expect("network app shutdown");
}

#[test]
fn disconnect_ffi_propagates_native_command_backpressure() {
    let fabric = LoopbackFabric::new();
    let mut app = boot_app(16_004, &fabric);
    enter_world(&mut app.world, |scope| {
        let type_id = MessageTypeId::from_path("acacia::test", "DisconnectPressure");
        scope.with_mut(|world| {
            let net = world.resource::<NetworkSession>();
            net.register_raw_send(type_id, ChannelKind::ReliableOrdered)
                .unwrap();

            let mut accepted = 0;
            loop {
                match net.send_raw(ConnectionId(77), type_id, ChannelKind::ReliableOrdered, &[]) {
                    Ok(()) => {
                        accepted += 1;
                        assert!(accepted <= 4_096);
                    }
                    Err(NetError::Backpressure) => break,
                    Err(error) => panic!("unexpected command queue result: {error}"),
                }
            }
        });

        assert_eq!(ffi::acacia_net_disconnect(77), net_status::Backpressure);
    })
    .expect("no world is bound");
    app.run_once();
    app.shutdown().expect("network app shutdown");
}

#[test]
fn managed_bridge_restart_advances_the_world_generation_after_native_transport() {
    let fabric = LoopbackFabric::new();
    let mut app = boot_app(16_006, &fabric);
    enter_world(&mut app.world, |scope| {
        scope.with_mut(|world| {
            world
                .resource::<ReplicationBridgeSession>()
                .transition(acacia_net::replication::ReplicationBridgeRole::Offline, 91)
                .unwrap();
        });
        assert_eq!(ffi::acacia_net_ecs_ir_set_session(1), StatusCode::Ok as u32);
        scope.with_mut(|world| {
            let bridge = world.resource::<ReplicationBridgeSession>();
            assert_eq!(bridge.status().generation, 92);
            bridge.connect_peer(ConnectionId(3)).unwrap();
            bridge
                .enqueue_outbound(ConnectionId(3), b"old-session".to_vec())
                .unwrap();
        });
        assert_eq!(ffi::acacia_net_ecs_ir_set_session(0), StatusCode::Ok as u32);
        scope.with_mut(|world| {
            let bridge = world.resource::<ReplicationBridgeSession>();
            assert_eq!(bridge.status().generation, 93);
            assert!(bridge.peers().is_empty());
            assert_eq!(
                bridge.next_outbound_len(),
                Err(acacia_net::replication::ReplicationBridgeError::Offline)
            );
        });
        assert_eq!(ffi::acacia_net_ecs_ir_set_session(1), StatusCode::Ok as u32);
        scope.with_mut(|world| {
            assert!(
                world
                    .resource::<ReplicationBridgeSession>()
                    .next_outbound_len()
                    .unwrap()
                    .is_none()
            );
        });
    })
    .expect("no world is bound");
    app.shutdown().expect("network app shutdown");
}
