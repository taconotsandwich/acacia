use super::*;

#[test]
fn pending_budget_defers_without_evicting_ack_history() {
    const FLOOD_COUNT: usize = 256;

    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7160);
    let mut client = make_client(&fabric, 7161);
    client
        .world
        .resource::<NetworkSession>()
        .connect(addr(7160))
        .unwrap();

    assert!(pump_until(
        &mut server,
        &mut client,
        |server, _client| !server
            .world
            .resource::<NetworkSession>()
            .connections()
            .is_empty(),
        50,
    ));

    let target = server.world.spawn();
    server.world.insert(
        target,
        Health {
            current: 100.0,
            max: 100.0,
        },
    );
    let mut flood = Vec::with_capacity(FLOOD_COUNT);
    for index in 0..FLOOD_COUNT {
        let entity = server.world.spawn();
        server.world.insert(
            entity,
            Health {
                current: index as f32,
                max: FLOOD_COUNT as f32,
            },
        );
        flood.push(entity);
    }

    let connection = server.world.resource::<NetworkSession>().connections()[0];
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
            state.baselines.len() == FLOOD_COUNT + 1
                && state.pending_records().is_empty()
                && mapped_client_entity(server, client, target)
                    .and_then(|entity| client.world.get_component::<Health>(entity))
                    .is_some()
        },
        100,
    ));
    let client_target = mapped_client_entity(&server, &client, target).unwrap();
    let client_flood: Vec<_> = flood
        .iter()
        .map(|entity| mapped_client_entity(&server, &client, *entity).unwrap())
        .collect();

    server
        .world
        .get_component_mut::<Health>(target)
        .unwrap()
        .current = 50.0;
    server.update();
    let target_first_tick = server
        .world
        .resource::<ReplicationAcks>()
        .get(connection)
        .unwrap()
        .pending_records()
        .get(&(target, health_type))
        .map(|record| record.tick)
        .expect("target pending update");

    for entity in &flood {
        server
            .world
            .get_component_mut::<Health>(*entity)
            .unwrap()
            .current += 1.0;
    }
    server.update();

    let state = server
        .world
        .resource::<ReplicationAcks>()
        .get(connection)
        .unwrap();
    assert_eq!(state.pending_records().len(), FLOOD_COUNT);
    assert!(state
        .pending_records()
        .get(&(target, health_type))
        .is_some_and(|record| record.tick == target_first_tick));

    server
        .world
        .get_component_mut::<Health>(target)
        .unwrap()
        .current = 100.0;
    server.update();

    assert!(pump_until(
        &mut server,
        &mut client,
        |server, client| {
            let state = server
                .world
                .resource::<ReplicationAcks>()
                .get(connection)
                .unwrap();
            let target_reverted = client
                .world
                .get_component::<Health>(client_target)
                .is_some_and(|health| health.current == 100.0);
            let flood_converged = client_flood.iter().enumerate().all(|(index, entity)| {
                client
                    .world
                    .get_component::<Health>(*entity)
                    .is_some_and(|health| health.current == index as f32 + 1.0)
            });
            state.pending_records().is_empty() && target_reverted && flood_converged
        },
        40,
    ));
}

#[test]
fn cold_start_crossing_pending_boundary_sends_each_entry_once() {
    const ENTITY_COUNT: usize = 257;

    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7164);
    let mut client = make_client(&fabric, 7165);
    instrument_replication_traffic(&mut client);
    client
        .world
        .resource::<NetworkSession>()
        .connect(addr(7164))
        .unwrap();

    assert!(pump_until(
        &mut server,
        &mut client,
        |server, _client| !server
            .world
            .resource::<NetworkSession>()
            .connections()
            .is_empty(),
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

    let connection = server.world.resource::<NetworkSession>().connections()[0];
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
    let first_network_id = NetworkEntityId::new(1).unwrap();
    let single_spawn_frame_bytes =
        ReplicationMessage::single_entry_frame_len(0, first_network_id, Health::wire_id().raw(), 8)
            .saturating_add(first_network_id.encoded_len());
    server
        .world
        .resource_mut::<ReplicationBudgets>()
        .max_frame_bytes_per_message = single_spawn_frame_bytes;
    client
        .world
        .resource::<NetworkSession>()
        .connect(addr(7166))
        .unwrap();

    assert!(pump_until(
        &mut server,
        &mut client,
        |server, _client| !server
            .world
            .resource::<NetworkSession>()
            .connections()
            .is_empty(),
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
    let connection = server.world.resource::<NetworkSession>().connections()[0];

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
    client
        .world
        .resource::<NetworkSession>()
        .connect(addr(7162))
        .unwrap();

    assert!(pump_until(
        &mut server,
        &mut client,
        |server, _client| !server
            .world
            .resource::<NetworkSession>()
            .connections()
            .is_empty(),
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
    let connection = server.world.resource::<NetworkSession>().connections()[0];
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
