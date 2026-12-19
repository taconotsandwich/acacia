use super::*;

// ---------------------------------------------------------------------------
// Postcard wire-format size cap on Vec<_> length headers.
//
// A hostile peer can ship a small frame whose internal
// `entries: Vec<DeltaEntry>` length prefix claims, say, 1e6. The shared decode
// helpers cap the input at MAX_APPLICATION_PAYLOAD_BYTES, and postcard does not
// expose a sequence allocation hint larger than the bytes remaining in that
// capped input. The malformed frame must fail without a large pre-allocation.
// ---------------------------------------------------------------------------

#[test]
fn replication_wire_rejects_oversize_vec_header() {
    use acacia_net::core::codec::{decode_payload, encode, try_decode_frame};
    use acacia_net::replication::{DeltaEntry, ReplicationMessage};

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
    let mut encoded = encode(acacia_net::ChannelKind::ReliableOrdered, &msg).unwrap();
    let frame = try_decode_frame(&mut encoded).unwrap().unwrap();
    let mut bytes = frame.payload.to_vec();

    // Layout for these one-byte postcard varints:
    //   bytes[0]    = tick (42)
    //   bytes[1]    = spawns.len() (1)
    //   bytes[2]    = spawns[0] (1)
    //   bytes[3]    = despawns.len() (0)
    //   bytes[4]    = removals.len() (0)
    //   bytes[5]    = entries.len() (1)
    //   bytes[6..]  = entries
    //
    // Sanity-check the original length header before tampering.
    const ENTRIES_LEN_OFFSET: usize = 5;
    assert_eq!(bytes[ENTRIES_LEN_OFFSET], 1, "wire format moved; update this test");

    // Overwrite the length header with a wildly oversized value. 1e6 entries
    // at ~32 bytes each would be ~32 MiB of pre-allocation, well past
    // MAX_APPLICATION_PAYLOAD_BYTES. Its postcard varint is three bytes, so
    // replacing the original one-byte header moves the entry from offset 6 to
    // offset 8 without making the frame materially larger.
    let crafted_len = postcard::to_allocvec(&1_000_000_usize).expect("encode crafted length");
    assert_eq!(crafted_len, [0xc0, 0x84, 0x3d]);
    let replaced = bytes
        .splice(ENTRIES_LEN_OFFSET..ENTRIES_LEN_OFFSET + 1, crafted_len)
        .collect::<Vec<_>>();
    assert_eq!(replaced, [1]);

    // Sanity: the entire tampered buffer is still tiny (the real payload
    // didn't grow). This is exactly the asymmetry the DoS exploits.
    assert!(
        bytes.len() < 1024,
        "tampered buffer should still be tiny; got {}",
        bytes.len()
    );
    let err = decode_payload::<ReplicationMessage>(&frame.header, &bytes)
        .expect_err("crafted oversize Vec header must fail to deserialize");
    // The error should surface as a Codec error. We do not pin the postcard
    // error string; the contract is that decoding fails instead of allocating
    // space for 1e6 entries.
    match err {
        acacia_net::NetError::Codec(_) => {}
        other => panic!("expected NetError::Codec, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// `ReplicationState` cache-hit behavior.
//
// This test asserts the invariant: on a tick where the row's slot
// tick has not advanced, `encode_full_into` is not called and the cached
// bytes are reused.
//
// Miss count is observed via the `ReplicationState::miss_count`
// accessor (instrumentation added in `replication/systems.rs` for
// this test).
// ---------------------------------------------------------------------------

#[test]
fn encode_full_cache_avoids_recompute_on_unchanged_entity() {
    use acacia_net::replication::systems::ReplicationState;
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7300);
    let mut client = make_client(&fabric, 7301);

    // Establish the connection so the server-side delta build sees a
    // connection to ship to. Without a connection, `net_sync_server`
    // bails before reaching the cache path.
    client.world.resource::<NetSession>().connect(addr(7300)).unwrap();
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, _c| !s.world.resource::<NetSession>().connections().is_empty(),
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

    let miss_count_warmup = server.world.resource::<ReplicationState>().miss_count();
    assert!(
        miss_count_warmup >= 1,
        "expected at least one cache miss during warm-up; got {miss_count_warmup}"
    );
    let cache_len_warmup = server.world.resource::<ReplicationState>().len();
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

    let miss_count_after = server.world.resource::<ReplicationState>().miss_count();
    assert_eq!(
        miss_count_after, miss_count_warmup,
        "ReplicationState::miss_count must not grow on ticks where the entity is \
         unchanged; expected {miss_count_warmup} \
         (warm-up), got {miss_count_after} after two idle ticks"
    );
}
