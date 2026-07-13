use super::*;

#[test]
fn cold_start_crossing_pending_boundary_sends_each_entry_once() {
    const ENTITY_COUNT: usize = 257;

    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7164);
    let mut client = make_client(&fabric, 7165);
    instrument_replication_traffic(&mut client);
    client.world.resource::<Net>().connect(addr(7164)).unwrap();

    assert!(pump_until(
        &mut server,
        &mut client,
        |server, _client| !server.world.resource::<Net>().connections().is_empty(),
        50,
    ));

    let mut entities = Vec::with_capacity(ENTITY_COUNT);
    for index in 0..ENTITY_COUNT {
        let entity = server.world.spawn();
        server.world.insert(
            entity,
            Health {
                current: index as f32,
                max: ENTITY_COUNT as f32,
            },
        );
        entities.push(entity);
    }

    let connection = server.world.resource::<Net>().connections()[0];
    assert!(pump_until(
        &mut server,
        &mut client,
        |server, client| {
            let state = server
                .world
                .resource::<ReplicationAcks>()
                .get(connection)
                .unwrap();
            state.baselines.len() == ENTITY_COUNT
                && state.pending_records().is_empty()
                && mapped_client_entity(server, client, *entities.last().unwrap())
                    .and_then(|entity| client.world.get_component::<Health>(entity))
                    .is_some()
        },
        20,
    ));

    let traffic = client.world.resource::<ReplicationTraffic>();
    assert_eq!(traffic.entries, ENTITY_COUNT);
    assert_eq!(traffic.full_entries, ENTITY_COUNT);
    assert_eq!(traffic.max_entries_per_message, 256);
}

#[test]
fn injected_frame_budget_splits_cold_start_without_duplicate_entries() {
    const ENTITY_COUNT: usize = 3;
    const MAX_STEPS: usize = ENTITY_COUNT * 4 + 8;

    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7166);
    let mut client = make_client(&fabric, 7167);
    instrument_replication_traffic(&mut client);
    server
        .world
        .resource_mut::<ReplicationBudgets>()
        .max_frame_bytes_per_message = ReplicationMessage::single_entry_frame_len(8);
    client.world.resource::<Net>().connect(addr(7166)).unwrap();

    assert!(pump_until(
        &mut server,
        &mut client,
        |server, _client| !server.world.resource::<Net>().connections().is_empty(),
        MAX_STEPS,
    ));

    let mut entities = Vec::new();
    for index in 0..ENTITY_COUNT {
        let entity = server.world.spawn();
        server.world.insert(
            entity,
            Health {
                current: index as f32,
                max: ENTITY_COUNT as f32,
            },
        );
        entities.push(entity);
    }
    let connection = server.world.resource::<Net>().connections()[0];

    assert!(pump_until(
        &mut server,
        &mut client,
        |server, client| {
            let state = server
                .world
                .resource::<ReplicationAcks>()
                .get(connection)
                .unwrap();
            state.baselines.len() == ENTITY_COUNT
                && state.pending_records().is_empty()
                && entities.iter().all(|entity| {
                    mapped_client_entity(server, client, *entity)
                        .and_then(|entity| client.world.get_component::<Health>(entity))
                        .is_some()
                })
        },
        MAX_STEPS,
    ));

    let traffic = client.world.resource::<ReplicationTraffic>();
    assert_eq!(traffic.entries, ENTITY_COUNT);
    assert_eq!(traffic.max_entries_per_message, 1);
}

#[test]
fn crossed_two_field_updates_converge_after_acknowledged_baseline() {
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7162);
    let mut client = make_client(&fabric, 7163);
    client.world.resource::<Net>().connect(addr(7162)).unwrap();

    assert!(pump_until(
        &mut server,
        &mut client,
        |server, _client| !server.world.resource::<Net>().connections().is_empty(),
        50,
    ));

    let entity = server.world.spawn();
    server.world.insert(
        entity,
        Health {
            current: 0.0,
            max: 0.0,
        },
    );
    let connection = server.world.resource::<Net>().connections()[0];
    let health_type = ComponentTypeId::of::<Health>();
    assert!(pump_until(
        &mut server,
        &mut client,
        |server, client| {
            let state = server
                .world
                .resource::<ReplicationAcks>()
                .get(connection)
                .unwrap();
            state.baselines.contains_key(&(entity, health_type))
                && state.pending_records().is_empty()
                && mapped_client_entity(server, client, entity)
                    .and_then(|entity| client.world.get_component::<Health>(entity))
                    .is_some_and(|health| health.current == 0.0 && health.max == 0.0)
        },
        30,
    ));
    let client_entity = mapped_client_entity(&server, &client, entity).unwrap();

    {
        let health = server.world.get_component_mut::<Health>(entity).unwrap();
        health.current = 1.0;
        health.max = 0.0;
    }
    server.update();

    {
        let health = server.world.get_component_mut::<Health>(entity).unwrap();
        health.current = 0.0;
        health.max = 1.0;
    }
    server.update();

    assert_eq!(
        server
            .world
            .resource::<ReplicationAcks>()
            .get(connection)
            .unwrap()
            .pending_records()
            .contains_key(&(entity, health_type)) as usize,
        1,
        "the C update must wait until the B baseline is acknowledged"
    );

    client.update();
    assert_eq!(
        client.world.get_component::<Health>(client_entity),
        Some(&Health {
            current: 1.0,
            max: 0.0,
        })
    );

    assert!(pump_until(
        &mut server,
        &mut client,
        |server, client| {
            let state = server
                .world
                .resource::<ReplicationAcks>()
                .get(connection)
                .unwrap();
            let converged = client.world.get_component::<Health>(client_entity)
                == Some(&Health {
                    current: 0.0,
                    max: 1.0,
                });
            converged && state.pending_records().is_empty()
        },
        30,
    ));

    server.update();
    assert!(server
        .world
        .resource::<ReplicationAcks>()
        .get(connection)
        .unwrap()
        .pending_records()
        .is_empty());
    assert_eq!(
        client.world.get_component::<Health>(client_entity),
        Some(&Health {
            current: 0.0,
            max: 1.0,
        })
    );
}

// ---------------------------------------------------------------------------
// 4) Ack progression test.
//
//    Mechanical test: server's per-connection state's last_acked_tick is 0
//    initially; on receipt of an ack the state advances; pending entries
//    promote into baselines.
// ---------------------------------------------------------------------------
