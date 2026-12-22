use acacia_net::core::net::NetEvent;

use super::*;

// ---------------------------------------------------------------------------
// 4) Ack progression test.
//
//    Mechanical test: server's per-connection state's last_acked_tick is 0
//    initially; on receipt of an ack the state advances; pending entries
//    promote into baselines.
// ---------------------------------------------------------------------------

#[test]
fn ack_progression_advances_baseline() {
    let mut state = ConnectionAckState::new();
    assert_eq!(state.last_acked_tick, 0);
    assert!(state.baselines.is_empty());

    // Simulate the server having sent tick 1.
    let e = acacia_core::Entity::new(0, 1);
    let tid = acacia_core::ComponentTypeId::from_raw_unchecked(99);
    state.insert_pending(e, tid, 1, vec![1; 8]);

    // Ack tick 1: baseline becomes tick-1 bytes, pending shrinks.
    assert_eq!(state.advance_ack(1), 1);
    assert_eq!(state.last_acked_tick, 1);
    assert_eq!(state.baselines[&(e, tid)].as_ref(), [1; 8]);
    assert!(!state.pending_records().contains_key(&(e, tid)));

    state.insert_pending(e, tid, 3, vec![3; 8]);
    assert_eq!(state.advance_ack(3), 3);
    assert_eq!(state.last_acked_tick, 3);
    assert_eq!(state.baselines[&(e, tid)].as_ref(), [3; 8]);
    assert!(state.pending_records().is_empty());

    // Subsequent older ack is a no-op.
    assert_eq!(state.advance_ack(2), 3);
    assert_eq!(state.last_acked_tick, 3);
}

#[test]
fn ack_progression_end_to_end() {
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7200);
    let mut client = make_client(&fabric, 7201);

    client.world.resource::<NetSession>().connect(addr(7200)).unwrap();
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, _c| !s.world.resource::<NetSession>().connections().is_empty(),
            50,
        ),
        "server never saw client connection"
    );

    let _server_entity = {
        let e = server.world.spawn();
        server.world.insert(
            e,
            Health {
                current: 100.0,
                max: 100.0,
            },
        );
        e
    };
    // Server's per-conn last_acked_tick is 0 before sync.
    let conn: ConnectionId = server.world.resource::<NetSession>().connections()[0];
    {
        let acks = server.world.resource::<ReplicationAcks>();
        assert_eq!(
            acks.get(conn).map(|s| s.last_acked_tick).unwrap_or(0),
            0,
            "baseline last_acked_tick should be 0 before any ack"
        );
    }

    // Pump until baselines advance.
    let advanced = pump_until(
        &mut server,
        &mut client,
        |s, _c| {
            let acks = s.world.resource::<ReplicationAcks>();
            acks.get(conn).map(|st| st.last_acked_tick > 0).unwrap_or(false)
        },
        50,
    );
    assert!(
        advanced,
        "server's last_acked_tick never advanced past 0; final state: {:?}",
        server
            .world
            .resource::<ReplicationAcks>()
            .get(conn)
            .map(|s| s.last_acked_tick)
    );
}

#[test]
fn replication_acks_disconnect_cleanup() {
    use acacia_net::replication::ConnectionAckState;
    // Direct mechanical test: pre-populate ReplicationAcks, simulate
    // disconnect via the systems path, observe the entry is removed.

    let mut world = World::new();
    let mut acks = ReplicationAcks::default();
    let conn = ConnectionId(42);
    let state: &mut ConnectionAckState = acks.ensure(conn);
    state.last_acked_tick = 7;
    world.insert_resource(acks);

    // Register and emit a Disconnected event. The event must flow through
    // the double-buffered queue (swap then read) just like in production.
    world.register_event::<NetEvent>();
    world.send_event(NetEvent::Disconnected {
        conn,
        reason: acacia_net::DisconnectReason::LocalClose,
    });
    world.swap_events();

    acacia_net::replication::systems::net_recv_disconnect(&mut world);

    let acks = world.resource::<ReplicationAcks>();
    assert!(
        acks.get(conn).is_none(),
        "ReplicationAcks entry for {conn:?} should be removed after Disconnected"
    );
}
