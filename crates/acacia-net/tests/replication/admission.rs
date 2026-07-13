use super::*;

#[test]
fn end_to_end_health_mirrors_within_one_tick_of_mutation() {
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7100);
    let mut client = make_client(&fabric, 7101);

    // Connect client -> server.
    client.world.resource::<Net>().connect(addr(7100)).unwrap();

    // Drive both apps until we see Connected on the server side.
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, _c| !s.world.resource::<Net>().connections().is_empty(),
            50,
        ),
        "server never saw client connection"
    );

    let client_decoy = client.world.spawn();

    // Server: spawn an entity, attach Health.
    let server_entity = {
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

    // First sync: drive ticks until the client sees Health.current == 100.0
    // (initial full snapshot).
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, c| {
                mapped_client_entity(s, c, server_entity)
                    .and_then(|entity| c.world.get_component::<Health>(entity))
                    .map(|h| (h.current - 100.0).abs() < 0.001 && (h.max - 100.0).abs() < 0.001)
                    .unwrap_or(false)
            },
            20,
        ),
        "client never observed initial Health"
    );
    let client_entity = mapped_client_entity(&server, &client, server_entity).unwrap();
    assert_ne!(client_entity, server_entity);
    assert_ne!(client_entity, client_decoy);

    // Mutate Health.current on the server.
    {
        let h = server
            .world
            .get_component_mut::<Health>(server_entity)
            .unwrap();
        h.current = 50.0;
    }

    // Within 1 tick of mutation, the client should see current == 50.0.
    // We give it 5 pumps for safety (the loopback pumper delivers in 1-2
    // pumps).
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |_s, c| c
                .world
                .get_component::<Health>(client_entity)
                .map(|h| (h.current - 50.0).abs() < 0.001)
                .unwrap_or(false),
            10,
        ),
        "client never observed Health.current = 50.0; got {:?}",
        client.world.get_component::<Health>(client_entity)
    );

    // Max should be unchanged.
    let h = client.world.get_component::<Health>(client_entity).unwrap();
    assert!(
        (h.max - 100.0).abs() < 0.001,
        "Health.max changed unexpectedly"
    );
}

#[test]
fn unacked_health_update_survives_unrelated_archetype_move() {
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7150);
    let mut client = make_client(&fabric, 7151);
    client.world.resource::<Net>().connect(addr(7150)).unwrap();

    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, _c| !s.world.resource::<Net>().connections().is_empty(),
            50,
        ),
        "server never observed client connection"
    );

    let server_entity = server.world.spawn();
    server.world.insert(
        server_entity,
        Health {
            current: 100.0,
            max: 100.0,
        },
    );
    let health_type = ComponentTypeId::of::<Health>();
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, c| {
                let baseline_acked = s
                    .world
                    .resource::<Net>()
                    .connections()
                    .first()
                    .and_then(|conn| s.world.resource::<ReplicationAcks>().get(*conn))
                    .is_some_and(|state| {
                        state.baselines.contains_key(&(server_entity, health_type))
                    });
                let client_has_health = mapped_client_entity(s, c, server_entity)
                    .and_then(|entity| c.world.get_component::<Health>(entity))
                    .is_some();
                baseline_acked && client_has_health
            },
            30,
        ),
        "initial Health baseline was never acknowledged"
    );

    let connection = server.world.resource::<Net>().connections()[0];
    server
        .world
        .get_component_mut::<Health>(server_entity)
        .unwrap()
        .current = 50.0;
    server.update();

    let pending_after_change = server
        .world
        .resource::<ReplicationAcks>()
        .get(connection)
        .unwrap()
        .pending_records()
        .contains_key(&(server_entity, health_type)) as usize;
    assert_eq!(pending_after_change, 1);

    server.world.insert(server_entity, StructuralMarker);
    server.update();

    let pending_after_move = server
        .world
        .resource::<ReplicationAcks>()
        .get(connection)
        .unwrap()
        .pending_records()
        .contains_key(&(server_entity, health_type)) as usize;
    assert_eq!(
        pending_after_move, 1,
        "the unacknowledged Health delta must remain pending across an unrelated archetype move"
    );
}

#[test]
fn value_reverted_before_ack_is_resent_against_promoted_baseline() {
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7152);
    let mut client = make_client(&fabric, 7153);
    client.world.resource::<Net>().connect(addr(7152)).unwrap();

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
    let connection = server.world.resource::<Net>().connections()[0];
    let health_type = ComponentTypeId::of::<Health>();

    assert!(pump_until(
        &mut server,
        &mut client,
        |server, client| {
            mapped_client_entity(server, client, server_entity)
                .and_then(|entity| client.world.get_component::<Health>(entity))
                .is_some()
                && server
                    .world
                    .resource::<ReplicationAcks>()
                    .get(connection)
                    .is_some_and(|state| {
                        state.baselines.contains_key(&(server_entity, health_type))
                            && state.pending_records().is_empty()
                    })
        },
        30,
    ));
    let client_entity = mapped_client_entity(&server, &client, server_entity).unwrap();

    server
        .world
        .get_component_mut::<Health>(server_entity)
        .unwrap()
        .current = 50.0;
    server.update();
    server
        .world
        .get_component_mut::<Health>(server_entity)
        .unwrap()
        .current = 100.0;
    server.update();

    client.update();
    assert_eq!(
        client
            .world
            .get_component::<Health>(client_entity)
            .unwrap()
            .current,
        50.0
    );

    assert!(pump_until(
        &mut server,
        &mut client,
        |server, client| {
            let client_reverted = client
                .world
                .get_component::<Health>(client_entity)
                .is_some_and(|health| health.current == 100.0);
            let server_settled = server
                .world
                .resource::<ReplicationAcks>()
                .get(connection)
                .is_some_and(|state| state.pending_records().is_empty());
            client_reverted && server_settled
        },
        30,
    ));
}

#[test]
fn pending_budget_defers_without_evicting_ack_history() {
    const FLOOD_COUNT: usize = 256;

    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7160);
    let mut client = make_client(&fabric, 7161);
    client.world.resource::<Net>().connect(addr(7160)).unwrap();

    assert!(pump_until(
        &mut server,
        &mut client,
        |server, _client| !server.world.resource::<Net>().connections().is_empty(),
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
