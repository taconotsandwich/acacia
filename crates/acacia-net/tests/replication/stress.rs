use super::*;

#[test]
fn large_sparse_world_processes_only_changed_replication_rows() {
    use acacia_net::replication::systems::ReplicationState;

    const ENTITY_COUNT: usize = 16_384;
    const CHANGED_COUNT: usize = 32;

    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7350);
    let mut client = make_client(&fabric, 7351);
    instrument_replication_traffic(&mut client);
    client
        .world
        .resource::<NetworkSession>()
        .connect(addr(7350))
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

    let mut server_entities = Vec::with_capacity(ENTITY_COUNT);
    for index in 0..ENTITY_COUNT {
        let entity = server.world.spawn();
        server.world.insert(
            entity,
            Health {
                current: index as f32,
                max: ENTITY_COUNT as f32,
            },
        );
        server_entities.push(entity);
    }

    let connection = server.world.resource::<NetworkSession>().connections()[0];
    assert!(pump_until(
        &mut server,
        &mut client,
        |server, client| {
            let cache_ready = server.world.resource::<ReplicationState>().len() == ENTITY_COUNT;
            let ack_ready = server
                .world
                .resource::<ReplicationAcks>()
                .get(connection)
                .is_some_and(|state| {
                    state.baselines.len() == ENTITY_COUNT && state.pending_records().is_empty()
                });
            let client_ready =
                mapped_client_entity(server, client, *server_entities.last().unwrap())
                    .and_then(|entity| client.world.get_component::<Health>(entity))
                    .is_some();
            cache_ready && ack_ready && client_ready
        },
        256,
    ));

    {
        let traffic = client.world.resource::<ReplicationTraffic>();
        assert_eq!(traffic.entries, ENTITY_COUNT);
        assert_eq!(traffic.full_entries, ENTITY_COUNT);
        assert_eq!(traffic.max_entries_per_message, 256);
    }

    server.update();
    client.update();

    let misses_before = server.world.resource::<ReplicationState>().miss_count();
    for entity in server_entities.iter().take(CHANGED_COUNT) {
        server
            .world
            .get_component_mut::<Health>(*entity)
            .unwrap()
            .current += 1.0;
    }

    server.update();

    assert_eq!(
        server.world.resource::<ReplicationState>().miss_count() - misses_before,
        CHANGED_COUNT
    );
    let ack_state = server
        .world
        .resource::<ReplicationAcks>()
        .get(connection)
        .unwrap();
    assert_eq!(ack_state.pending_records().len(), CHANGED_COUNT);

    client.update();
    for (index, entity) in server_entities.iter().take(CHANGED_COUNT).enumerate() {
        let client_entity = mapped_client_entity(&server, &client, *entity).unwrap();
        assert_eq!(
            client
                .world
                .get_component::<Health>(client_entity)
                .unwrap()
                .current,
            index as f32 + 1.0
        );
    }
}
