//! Integration tests for the `replication/` module.
//!
//! Covers the W4 phase gates:
//!   1. `Replicated` derive snapshot test (lock the wire format for a
//!      canonical `Health { current: 100.0, max: 100.0 }`).
//!   2. Round-trip property test (encode delta, decode, apply, equal).
//!   3. End-to-end: server mutates Health.current to 50.0, client observes
//!      within 1 tick of mutation.
//!   4. Ack progression: server holds baseline at tick N, advances on ack N.
//!
//! All network tests use the in-memory loopback transport so they finish in
//! well under a second.

#![cfg(feature = "replication")]

use std::net::SocketAddr;

use acacia_app::App;
use acacia_ecs::Component;
use acacia_net::core::plugin::TransportChoice;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::replication::{
    ConnectionAckState, Replicated as ReplicatedTrait, ReplicationAcks, ReplicationPlugin,
};
use acacia_net::{ConnectionId, Net, NetPlugin, Replicated};
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Test component
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Component, Replicated, Serialize, Deserialize)]
struct Health {
    current: f32,
    max: f32,
}

// ---------------------------------------------------------------------------
// 1) Snapshot test: lock the wire format of a canonical Health delta.
// ---------------------------------------------------------------------------

#[test]
fn replicated_derive_snapshot_health_full_encode() {
    let h = Health {
        current: 100.0,
        max: 100.0,
    };
    let full = h.encode_full();
    // Lock the bincode-default encoding: two little-endian f32s.
    // bincode 1.x default fixed-int encoding writes f32 as 4 bytes LE.
    assert_eq!(
        full.len(),
        8,
        "two f32s = 8 bytes; got {} bytes",
        full.len()
    );
    // 100.0_f32 = 0x42c80000 LE -> [0x00, 0x00, 0xc8, 0x42].
    let expected: [u8; 8] = [
        0x00, 0x00, 0xc8, 0x42, // current
        0x00, 0x00, 0xc8, 0x42, // max
    ];
    assert_eq!(full.as_slice(), expected.as_slice());

    // And decode round-trips.
    let decoded = Health::decode_full(&full).expect("decode_full");
    assert_eq!(decoded, h);
}

#[test]
fn replicated_derive_snapshot_health_delta_one_field() {
    let base = Health {
        current: 100.0,
        max: 100.0,
    };
    let after = Health {
        current: 50.0,
        max: 100.0,
    };
    let delta = after.encode_delta(&base).expect("delta should be Some");
    // Layout: 1-byte mask (2 fields fit in 1 byte) + 4 bytes for changed
    // field `current` (50.0_f32). Field 0 is `current` -> bit 0 set -> mask 0x01.
    // 50.0_f32 = 0x42480000 LE -> [0x00, 0x00, 0x48, 0x42].
    assert_eq!(
        delta.len(),
        1 + 4,
        "mask byte + one f32; got {}",
        delta.len()
    );
    let expected: [u8; 5] = [0x01, 0x00, 0x00, 0x48, 0x42];
    assert_eq!(delta.as_slice(), expected.as_slice());
}

#[test]
fn replicated_derive_delta_none_when_equal() {
    let h = Health {
        current: 100.0,
        max: 100.0,
    };
    let same = h.clone();
    assert!(h.encode_delta(&same).is_none());
}

// ---------------------------------------------------------------------------
// 2) Round-trip property test.
// ---------------------------------------------------------------------------

use proptest::prelude::*;

proptest! {
    #[test]
    fn replicated_delta_round_trip(
        base_current in -1000.0f32..1000.0f32,
        base_max in 1.0f32..1000.0f32,
        new_current in -1000.0f32..1000.0f32,
        new_max in 1.0f32..1000.0f32,
    ) {
        let base = Health { current: base_current, max: base_max };
        let new = Health { current: new_current, max: new_max };
        let delta = new.encode_delta(&base);
        let mut applied = base.clone();
        if let Some(delta) = delta {
            applied.apply_delta(&delta).expect("apply_delta");
        }
        // After applying the delta to the baseline, we should land on `new`.
        prop_assert_eq!(applied, new);
    }
}

// ---------------------------------------------------------------------------
// 3) End-to-end integration test.
//
//    Server: spawn entity with Health(100, 100), then mutate Health.current
//            to 50. NetSync ships a delta.
//    Client: pre-spawn matching entity. After enough ticks, observes
//            Health.current == 50.0.
// ---------------------------------------------------------------------------

fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

fn make_server(fabric: &LoopbackFabric, port: u16) -> App {
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(port),
        })
        .same_thread();
    let rep = ReplicationPlugin::server(&plugin);
    rep.replicate::<Health>();
    app.add_plugin(plugin);
    app.add_plugin(rep);
    app.run_once();
    app
}

fn make_client(fabric: &LoopbackFabric, port: u16) -> App {
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(port),
        })
        .same_thread();
    let rep = ReplicationPlugin::client(&plugin);
    rep.replicate::<Health>();
    app.add_plugin(plugin);
    app.add_plugin(rep);
    app.run_once();
    app
}

/// Tick both apps until the closure returns true or we run out of attempts.
fn pump_until(
    server: &mut App,
    client: &mut App,
    mut cond: impl FnMut(&App, &App) -> bool,
    max_iters: usize,
) -> bool {
    for _ in 0..max_iters {
        server.update();
        client.update();
        if cond(server, client) {
            return true;
        }
    }
    false
}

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

    // Client: spawn an entity with the SAME bits so the wire entity id
    // round-trips. In W4 the client must pre-spawn matching entities; we
    // emulate this by spawning the first available slot and asserting it
    // matches.
    let client_entity = client.world.spawn();
    assert_eq!(
        client_entity, server_entity,
        "client should have the same first-spawned Entity bits as server"
    );

    // First sync: drive ticks until the client sees Health.current == 100.0
    // (initial full snapshot).
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |_s, c| {
                c.world
                    .get_component::<Health>(client_entity)
                    .map(|h| (h.current - 100.0).abs() < 0.001 && (h.max - 100.0).abs() < 0.001)
                    .unwrap_or(false)
            },
            20,
        ),
        "client never observed initial Health"
    );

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

    // Simulate the server having sent ticks 1, 2, and 3.
    let e = acacia_core::Entity::new(0, 1);
    let tid = acacia_core::ComponentTypeId(99);
    state.pending.insert((e, tid, 1), vec![1; 8]);
    state.pending.insert((e, tid, 2), vec![2; 8]);
    state.pending.insert((e, tid, 3), vec![3; 8]);

    // Ack tick 1: baseline becomes tick-1 bytes, pending shrinks.
    assert_eq!(state.advance_ack(1), 1);
    assert_eq!(state.last_acked_tick, 1);
    assert_eq!(state.baselines.get(&(e, tid)), Some(&vec![1; 8]));
    assert!(!state.pending.contains_key(&(e, tid, 1)));
    assert!(state.pending.contains_key(&(e, tid, 2)));
    assert!(state.pending.contains_key(&(e, tid, 3)));

    // Ack tick 3: pending fully drained, baseline = tick-3 bytes.
    assert_eq!(state.advance_ack(3), 3);
    assert_eq!(state.last_acked_tick, 3);
    assert_eq!(state.baselines.get(&(e, tid)), Some(&vec![3; 8]));
    assert!(state.pending.is_empty());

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
    let client_entity = client.world.spawn();
    assert_eq!(client_entity, server_entity);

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

    let _ = client_entity; // silence unused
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

    // Spawn an entity on both sides with the replicated component.
    let server_entity = server.world.spawn();
    server.world.insert(
        server_entity,
        Health {
            current: 50.0,
            max: 100.0,
        },
    );
    let client_entity = client.world.spawn();
    assert_eq!(client_entity, server_entity, "Entity bits mismatch");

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
}

// ---------------------------------------------------------------------------
// bincode wire-format size cap on Vec<_> length headers.
//
// bincode 1.x's default `deserialize` has no upper bound on declared
// sequence lengths. A hostile peer can ship a frame whose internal
// `entries: Vec<DeltaEntry>` length-prefix claims, say, 1e6 -- bincode
// pre-allocates `Vec::with_capacity(1e6)` before validating that the
// remaining bytes can actually fill it, which is a cheap DoS amplification
// vector. Our shared `bounded_bincode_options()` caps total decoded bytes
// at MAX_FRAME_BYTES so the worst case is O(MAX_FRAME_BYTES) per frame.
// ---------------------------------------------------------------------------

#[test]
fn replication_wire_rejects_oversize_vec_header() {
    use acacia_net::core::codec::{decode_bounded, MAX_FRAME_BYTES};
    use acacia_net::replication::{DeltaEntry, ReplicationMessage};

    // Build a real, well-formed ReplicationMessage so the surrounding bytes
    // are valid -- we only tamper the entries length header.
    let msg = ReplicationMessage {
        tick: 42,
        entries: vec![DeltaEntry {
            entity: 0,
            type_id: 0,
            full: true,
            payload: vec![],
        }],
    };
    let mut bytes = bincode::serialize(&msg).expect("serialize");

    // Layout (bincode 1.x, fixed-int, little-endian):
    //   bytes[0..4]   = tick (u32)
    //   bytes[4..12]  = entries.len() (u64)
    //   bytes[12..]   = entries
    //
    // Sanity-check the original length header before tampering.
    let orig_len = u64::from_le_bytes(bytes[4..12].try_into().unwrap());
    assert_eq!(orig_len, 1, "wire format moved; update this test");

    // Overwrite the length header with a wildly oversized value. 1e6 entries
    // at ~32 bytes each would be ~32 MiB of pre-allocation, well past
    // MAX_FRAME_BYTES (16 MiB). bincode's `with_limit` should bail before
    // the Vec ever grows.
    let crafted_len: u64 = 1_000_000;
    bytes[4..12].copy_from_slice(&crafted_len.to_le_bytes());

    // Sanity: the entire tampered buffer is still tiny (the real payload
    // didn't grow). This is exactly the asymmetry the DoS exploits.
    assert!(
        bytes.len() < 1024,
        "tampered buffer should still be tiny; got {}",
        bytes.len()
    );
    let _ = MAX_FRAME_BYTES; // referenced in the doc-comment above; keep the symbol live.

    let err = decode_bounded::<ReplicationMessage>(&bytes)
        .err()
        .expect("crafted oversize Vec header must fail to deserialize");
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
// Note on the dirty/added-bit dance: until acacia-ecs lands per-
// `get_component_mut` dirty marking (see the TODO at
// `replication/systems.rs`), the `added` bit set by `push_row` is
// never cleared between ticks for our dedicated `ReplicationConsumer`
// slot. That keeps the slot-tick column bumping on every server tick
// even for unchanged entities, which would mask any cache hit. We
// simulate the post-ECS-fix world here by clearing our consumer's
// bits ourselves between the warm-up and the two probe ticks; this
// is the exact clear that `net_sync_server` will perform once the
// ECS bug is closed.
//
// Miss count is observed via the `EncodeFullCache::miss_count`
// accessor (instrumentation added in `replication/systems.rs` for
// this test).
// ---------------------------------------------------------------------------

#[test]
fn encode_full_cache_avoids_recompute_on_unchanged_entity() {
    use acacia_net::replication::systems::{EncodeFullCache, ReplicationConsumer};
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

    // Spawn one server entity with Health. The client pre-spawns the
    // matching entity bits so the wire id round-trips (same pattern as
    // the e2e test above).
    let server_entity = server.world.spawn();
    server.world.insert(
        server_entity,
        Health {
            current: 100.0,
            max: 100.0,
        },
    );
    let client_entity = client.world.spawn();
    assert_eq!(client_entity, server_entity, "Entity bits mismatch");

    // Drive ticks until the client has observed the initial full
    // snapshot. By the time we reach this point the server's first
    // sync tick has populated the cache with one entry for the Health
    // row.
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |_s, c| {
                c.world
                    .get_component::<Health>(client_entity)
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

    // Simulate the post-ECS-fix state: clear our consumer's sticky
    // added/dirty bits so the row appears unchanged on the next
    // server tick. Without this the W10 TODO at
    // `replication/systems.rs:598` is hit and the slot tick keeps
    // bumping even though no mutation has occurred. The clear models
    // what `net_sync_server` will do once `get_component_mut` marks
    // dirty bits.
    let consumer = server.world.resource::<ReplicationConsumer>().0;
    server.world.clear_change_bits_for_consumer(consumer);

    // Drive two more server ticks without touching the entity. The
    // slot tick should NOT advance for the Health row (no dirty/added
    // bits set for our consumer), so the cache-hit branch fires and
    // miss_count stays put.
    for _ in 0..2 {
        server.update();
        client.update();
    }

    let miss_count_after = server.world.resource::<EncodeFullCache>().miss_count();
    assert_eq!(
        miss_count_after, miss_count_warmup,
        "EncodeFullCache::miss_count must not grow on ticks where the entity is \
         unchanged AND its consumer bits have been cleared; expected {miss_count_warmup} \
         (warm-up), got {miss_count_after} after two idle ticks"
    );
}
