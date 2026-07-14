use super::*;

#[test]
fn replication_wire_rejects_oversize_vec_header() {
    use acacia_net::core::codec::decode_bounded;
    use acacia_net::replication::{DeltaEntry, ReplicationMessage};
    use acacia_net::MAX_APPLICATION_PAYLOAD_BYTES;

    // Build a real, well-formed ReplicationMessage so the surrounding bytes
    // are valid -- we only tamper the entries length header.
    let msg = ReplicationMessage {
        tick: 42,
        spawns: vec![NetworkEntityId::new(1).unwrap()],
        despawns: Vec::new(),
        removals: Vec::new(),
        entries: vec![DeltaEntry {
            entity: NetworkEntityId::new(1).unwrap(),
            type_id: 0,
            full: true,
            payload: vec![],
        }],
    };
    let mut bytes = bincode::serialize(&msg).expect("serialize");

    // Layout (bincode 1.x, fixed-int, little-endian):
    //   bytes[0..4]   = tick (u32)
    //   bytes[4..12]  = spawns.len() (u64)
    //   bytes[12..20] = spawns[0]
    //   bytes[20..28] = despawns.len() (u64)
    //   bytes[28..36] = removals.len() (u64)
    //   bytes[36..44] = entries.len() (u64)
    //   bytes[44..]   = entries
    //
    // Sanity-check the original length header before tampering.
    let orig_len = u64::from_le_bytes(bytes[36..44].try_into().unwrap());
    assert_eq!(orig_len, 1, "wire format moved; update this test");

    // Overwrite the length header with a wildly oversized value. 1e6 entries
    // at ~32 bytes each would be ~32 MiB of pre-allocation, well past
    // MAX_APPLICATION_PAYLOAD_BYTES. bincode's `with_limit` should bail before
    // the Vec ever grows.
    let crafted_len: u64 = 1_000_000;
    bytes[36..44].copy_from_slice(&crafted_len.to_le_bytes());

    // Sanity: the entire tampered buffer is still tiny (the real payload
    // didn't grow). This is exactly the asymmetry the DoS exploits.
    assert!(
        bytes.len() < 1024,
        "tampered buffer should still be tiny; got {}",
        bytes.len()
    );
    let _ = MAX_APPLICATION_PAYLOAD_BYTES;

    let err = decode_bounded::<ReplicationMessage>(&bytes)
        .expect_err("crafted oversize Vec header must fail to deserialize");
    // The error should surface as a Codec error; the exact bincode message
    // varies by version, so we don't pin a string -- the contract is that
    // the decode errors out instead of allocating 1e6 entries.
    match err {
        acacia_net::NetError::Codec(_) => {}
        other => panic!("expected NetError::Codec, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// `EncodeFullCache` cache-hit behavior.
//
// This test asserts the invariant: on a tick where the row's slot
// tick has not advanced, `encode_full` is not called and the cached
// bytes are reused.
//
// Miss count is observed via the `EncodeFullCache::miss_count`
// accessor (instrumentation added in `replication/systems.rs` for
// this test).
// ---------------------------------------------------------------------------

#[test]
fn encode_full_cache_avoids_recompute_on_unchanged_entity() {
    use acacia_net::replication::systems::EncodeFullCache;
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7300);
    let mut client = make_client(&fabric, 7301);

    // Establish the connection so the server-side delta build sees a
    // connection to ship to. Without a connection, `net_sync_server`
    // bails before reaching the cache path.
    client.world.resource::<Net>().connect(addr(7300)).unwrap();
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, _c| !s.world.resource::<Net>().connections().is_empty(),
            50,
        ),
        "server never observed client connection"
    );

    // Spawn one server entity with Health.
    let server_entity = server.world.spawn();
    server.world.insert(
        server_entity,
        Health {
            current: 100.0,
            max: 100.0,
        },
    );
    // Drive ticks until the client has observed the initial full
    // snapshot. By the time we reach this point the server's first
    // sync tick has populated the cache with one entry for the Health
    // row.
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, c| {
                mapped_client_entity(s, c, server_entity)
                    .and_then(|entity| c.world.get_component::<Health>(entity))
                    .map(|h| (h.current - 100.0).abs() < 0.001)
                    .unwrap_or(false)
            },
            20,
        ),
        "client never observed initial Health"
    );

    let miss_count_warmup = server.world.resource::<EncodeFullCache>().miss_count();
    assert!(
        miss_count_warmup >= 1,
        "expected at least one cache miss during warm-up; got {miss_count_warmup}"
    );
    let cache_len_warmup = server.world.resource::<EncodeFullCache>().len();
    assert_eq!(
        cache_len_warmup, 1,
        "expected one cached row (the Health component); got {cache_len_warmup}"
    );

    // Drive two more server ticks without touching the entity. The
    // component tick should not advance for the unchanged Health value, so the
    // cache-hit branch fires and miss_count stays put.
    for _ in 0..2 {
        server.update();
        client.update();
    }

    let miss_count_after = server.world.resource::<EncodeFullCache>().miss_count();
    assert_eq!(
        miss_count_after, miss_count_warmup,
        "EncodeFullCache::miss_count must not grow on ticks where the entity is \
         unchanged; expected {miss_count_warmup} \
         (warm-up), got {miss_count_after} after two idle ticks"
    );
}

#[test]
fn large_sparse_world_processes_only_changed_replication_rows() {
    use acacia_net::replication::systems::EncodeFullCache;

    const ENTITY_COUNT: usize = 16_384;
    const CHANGED_COUNT: usize = 32;

    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7350);
    let mut client = make_client(&fabric, 7351);
    instrument_replication_traffic(&mut client);
    client.world.resource::<Net>().connect(addr(7350)).unwrap();
    assert!(pump_until(
        &mut server,
        &mut client,
        |server, _client| !server.world.resource::<Net>().connections().is_empty(),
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

    let connection = server.world.resource::<Net>().connections()[0];
    assert!(pump_until(
        &mut server,
        &mut client,
        |server, client| {
            let cache_ready = server.world.resource::<EncodeFullCache>().len() == ENTITY_COUNT;
            let ack_ready = server
                .world
                .resource::<ReplicationAcks>()
                .get(connection)
                .is_some_and(|state| {
                    state.baselines.len() == ENTITY_COUNT && state.pending_records().is_empty()
                });
            let client_ready = mapped_client_entity(server, client, *server_entities.last().unwrap())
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

    let misses_before = server.world.resource::<EncodeFullCache>().miss_count();
    for entity in server_entities.iter().take(CHANGED_COUNT) {
        server
            .world
            .get_component_mut::<Health>(*entity)
            .unwrap()
            .current += 1.0;
    }

    server.update();

    assert_eq!(
        server.world.resource::<EncodeFullCache>().miss_count() - misses_before,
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
