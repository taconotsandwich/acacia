use super::*;

#[test]
fn ack_progression_advances_baseline() {
    let mut state = ConnectionAckState::new();
    assert_eq!(state.last_acked_tick, 0);
    assert!(state.baselines.is_empty());

    // Simulate the server having sent tick 1.
    let e = acacia_core::Entity::new(0, 1);
    let tid = acacia_core::ComponentTypeId(99);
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

    client.world.resource::<Net>().connect(addr(7200)).unwrap();
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, _c| !s.world.resource::<Net>().connections().is_empty(),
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
    let conn: ConnectionId = server.world.resource::<Net>().connections()[0];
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
            acks.get(conn)
                .map(|st| st.last_acked_tick > 0)
                .unwrap_or(false)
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

// ---------------------------------------------------------------------------
// W9 S-H2: `EncodeFullCache` invalidates entries when their entity is no
// longer alive. The cache otherwise leaks ~256 bytes per (entity, type)
// per despawn -- see W9_SECURITY.md H4.
// ---------------------------------------------------------------------------

#[test]
fn encode_full_cache_invalidates_on_entity_despawn() {
    use acacia_net::replication::systems::EncodeFullCache;
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7100);
    let mut client = make_client(&fabric, 7101);

    client.world.resource::<Net>().connect(addr(7100)).unwrap();
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, _c| !s.world.resource::<Net>().connections().is_empty(),
            50,
        ),
        "server never observed client connection"
    );

    // Spawn an entity on the server with the replicated component.
    let server_entity = server.world.spawn();
    server.world.insert(
        server_entity,
        Health {
            current: 50.0,
            max: 100.0,
        },
    );
    // Drive enough ticks for the server to encode and cache the
    // entity's full bytes.
    for _ in 0..20 {
        server.update();
        client.update();
    }
    let cache_size_before = server.world.resource::<EncodeFullCache>().len();
    assert!(
        cache_size_before > 0,
        "expected cache to contain the entity's encoded bytes"
    );
    let connection = server.world.resource::<Net>().connections()[0];
    let health_type = ComponentTypeId::of::<Health>();
    assert!(server
        .world
        .resource::<ReplicationAcks>()
        .get(connection)
        .is_some_and(|state| state.baselines.contains_key(&(server_entity, health_type))));

    // Despawn the entity on the server. The cache entry is now stale.
    server.world.despawn(server_entity);

    // Drive a few more ticks. The sweep at the top of net_sync_server
    // should drop the cache entry.
    for _ in 0..5 {
        server.update();
        client.update();
    }
    let cache_size_after = server.world.resource::<EncodeFullCache>().len();
    assert!(
        cache_size_after < cache_size_before,
        "EncodeFullCache should shrink after despawn; before={cache_size_before}, after={cache_size_after}"
    );
    assert_eq!(
        server
            .world
            .resource::<ReplicationTicks>()
            .get(server_entity, health_type),
        0
    );
    let ack_state = server
        .world
        .resource::<ReplicationAcks>()
        .get(connection)
        .unwrap();
    assert!(!ack_state
        .baselines
        .contains_key(&(server_entity, health_type)));
    assert!(!ack_state
        .pending_records()
        .contains_key(&(server_entity, health_type)));
}

#[test]
fn removed_component_state_is_bounded_across_readd_churn() {
    use acacia_net::replication::systems::EncodeFullCache;

    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7170);
    let mut client = make_client(&fabric, 7171);
    client.world.resource::<Net>().connect(addr(7170)).unwrap();
    assert!(pump_until(
        &mut server,
        &mut client,
        |s, _c| !s.world.resource::<Net>().connections().is_empty(),
        50,
    ));

    let server_entity = server.world.spawn();
    server.world.insert(
        server_entity,
        Health {
            current: 100.0,
            max: 100.0,
        },
    );
    let connection = server.world.resource::<Net>().connections()[0];
    let health_type = ComponentTypeId::of::<Health>();

    assert!(pump_until(
        &mut server,
        &mut client,
        |s, c| {
            let acknowledged = s
                .world
                .resource::<ReplicationAcks>()
                .get(connection)
                .is_some_and(|state| state.baselines.contains_key(&(server_entity, health_type)));
            acknowledged && mapped_client_entity(s, c, server_entity).is_some()
        },
        30,
    ));

    for cycle in 1..=4 {
        assert!(server.world.remove::<Health>(server_entity));
        server.update();

        assert_eq!(server.world.resource::<EncodeFullCache>().len(), 0);
        assert_eq!(
            server
                .world
                .resource::<ReplicationTicks>()
                .get(server_entity, health_type),
            0
        );
        {
            let state = server
                .world
                .resource::<ReplicationAcks>()
                .get(connection)
                .unwrap();
            assert!(!state.baselines.contains_key(&(server_entity, health_type)));
            assert!(!state
                .pending_records()
                .contains_key(&(server_entity, health_type)));
        }

        let current = cycle as f32 * 10.0;
        server.world.insert(
            server_entity,
            Health {
                current,
                max: 100.0,
            },
        );
        server.update();
        assert_eq!(server.world.resource::<EncodeFullCache>().len(), 1);

        assert!(pump_until(
            &mut server,
            &mut client,
            |s, c| {
                let client_current = mapped_client_entity(s, c, server_entity)
                    .and_then(|entity| c.world.get_component::<Health>(entity))
                    .map(|health| health.current);
                let state = s
                    .world
                    .resource::<ReplicationAcks>()
                    .get(connection)
                    .unwrap();
                let acked = state.baselines.contains_key(&(server_entity, health_type));
                let pending = state
                    .pending_records()
                    .contains_key(&(server_entity, health_type));
                client_current == Some(current) && acked && !pending
            },
            30,
        ));
    }
}

#[test]
fn removing_one_component_preserves_the_mapped_entity_and_other_state() {
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7180);
    let mut client = make_client(&fabric, 7181);
    client.world.resource::<Net>().connect(addr(7180)).unwrap();
    assert!(pump_until(
        &mut server,
        &mut client,
        |server, _client| !server.world.resource::<Net>().connections().is_empty(),
        50,
    ));

    let server_entity = server.world.spawn();
    server.world.insert(
        server_entity,
        Health {
            current: 100.0,
            max: 100.0,
        },
    );
    server
        .world
        .insert(server_entity, VersionedReplicated { value: 7 });
    let connection = server.world.resource::<Net>().connections()[0];
    let health_type = ComponentTypeId::of::<Health>();
    let versioned_type = ComponentTypeId::of::<VersionedReplicated>();

    assert!(pump_until(
        &mut server,
        &mut client,
        |server, client| {
            let acknowledged = server
                .world
                .resource::<ReplicationAcks>()
                .get(connection)
                .is_some_and(|state| {
                    state.baselines.contains_key(&(server_entity, health_type))
                        && state
                            .baselines
                            .contains_key(&(server_entity, versioned_type))
                });
            acknowledged
                && mapped_client_entity(server, client, server_entity).is_some_and(|entity| {
                    client.world.get_component::<Health>(entity).is_some()
                        && client
                            .world
                            .get_component::<VersionedReplicated>(entity)
                            == Some(&VersionedReplicated { value: 7 })
                })
        },
        50,
    ));
    let client_entity = mapped_client_entity(&server, &client, server_entity).unwrap();

    assert!(server.world.remove::<Health>(server_entity));
    assert!(pump_until(
        &mut server,
        &mut client,
        |server, client| {
            mapped_client_entity(server, client, server_entity) == Some(client_entity)
                && client
                    .world
                    .get_component::<Health>(client_entity)
                    .is_none()
                && client
                    .world
                    .get_component::<VersionedReplicated>(client_entity)
                    == Some(&VersionedReplicated { value: 7 })
        },
        50,
    ));
    assert!(client.world.is_alive(client_entity));

    server.world.insert(
        server_entity,
        Health {
            current: 25.0,
            max: 100.0,
        },
    );
    assert!(pump_until(
        &mut server,
        &mut client,
        |server, client| {
            mapped_client_entity(server, client, server_entity) == Some(client_entity)
                && client
                    .world
                    .get_component::<Health>(client_entity)
                    .is_some_and(|health| health.current == 25.0)
                && client
                    .world
                    .get_component::<VersionedReplicated>(client_entity)
                    == Some(&VersionedReplicated { value: 7 })
        },
        50,
    ));
}
