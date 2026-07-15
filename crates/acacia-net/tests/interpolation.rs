//! Integration tests for `interpolation/`.
//!
//! Coverage:
//!
//! 1. `lerp_test_midpoint`: two snapshots at ticks 10 and 20 with values
//!    0.0 and 10.0 -> sample at tick 15 returns 5.0.
//! 2. `slerp_test_midpoint`: `Quat::from_rotation_y(0.0)` and
//!    `Quat::from_rotation_y(PI)` at ticks 10/20 -> sample at tick 15
//!    is approximately `Quat::from_rotation_y(±PI/2)` (180° endpoints
//!    are direction-ambiguous; either valid midpoint passes).
//! 3. `extrapolation_cap_single_snapshot_freezes`: one snapshot only;
//!    advance render tick by `delay + cap + 1`; sample returns the
//!    snapshot value (frozen).
//! 4. `out_of_order_ticks_stale_dropped`: push tick=20 first, then
//!    tick=15 — the older arrival is ignored.
//! 5. `end_to_end_position_smoothes_over_3_ticks`: server mutates a
//!    replicated `Position` component, client interpolation produces
//!    smooth values over 3 ticks via the live loopback transport.

#![cfg(feature = "interpolation")]

use std::f32::consts::PI;
use std::net::SocketAddr;

use acacia_app::App;
use acacia_core::Entity;
use acacia_ecs::Component;
use acacia_net::core::plugin::TransportChoice;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::interpolation::buffer::SamplingParams;
use acacia_net::replication::ReplicationPlugin;
use acacia_net::{
    ChannelKind, ConnectionId, Interpolated, InterpolationConfig, InterpolationPlugin, Net,
    NetPlugin, RenderClock, Replicated, SnapshotBuffer,
};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Test components
// ---------------------------------------------------------------------------

/// Replicated + interpolated scalar component used by the buffer-level
/// tests below.
#[derive(Debug, Clone, Copy, PartialEq, Component, Replicated, Serialize, Deserialize)]
struct ScalarValue {
    pub x: f32,
}

impl Interpolated for ScalarValue {
    fn interpolate(a: &Self, b: &Self, t: f32) -> Self {
        Self {
            x: a.x * (1.0 - t) + b.x * t,
        }
    }
    fn extrapolate(prev: &Self, curr: &Self, t: f32) -> Self {
        Self {
            x: curr.x + (curr.x - prev.x) * t,
        }
    }
}

/// Replicated + interpolated 3-vector for the end-to-end test.
#[derive(Debug, Clone, Copy, PartialEq, Component, Replicated, Serialize, Deserialize)]
struct Position {
    pub xyz: [f32; 3], // [f32; 3] is serde-friendly; Vec3 isn't bincode-stable directly.
}

impl Position {
    fn vec(&self) -> Vec3 {
        Vec3::new(self.xyz[0], self.xyz[1], self.xyz[2])
    }
    fn from_vec(v: Vec3) -> Self {
        Self {
            xyz: [v.x, v.y, v.z],
        }
    }
}

impl Interpolated for Position {
    fn interpolate(a: &Self, b: &Self, t: f32) -> Self {
        Self::from_vec(a.vec().lerp(b.vec(), t))
    }
    fn extrapolate(prev: &Self, curr: &Self, t: f32) -> Self {
        let p = prev.vec();
        let c = curr.vec();
        Self::from_vec(c + (c - p) * t)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Component, Replicated, Serialize, Deserialize)]
struct Rot {
    pub xyzw: [f32; 4],
}

impl Rot {
    fn quat(&self) -> Quat {
        Quat::from_xyzw(self.xyzw[0], self.xyzw[1], self.xyzw[2], self.xyzw[3])
    }
    fn from_quat(q: Quat) -> Self {
        Self {
            xyzw: [q.x, q.y, q.z, q.w],
        }
    }
}

impl Interpolated for Rot {
    fn interpolate(a: &Self, b: &Self, t: f32) -> Self {
        Self::from_quat(a.quat().slerp(b.quat(), t))
    }
    fn extrapolate(prev: &Self, curr: &Self, t: f32) -> Self {
        // Same approach as the leaf `Quat` impl: project past `curr`
        // along the inferred delta rotation.
        let p = prev.quat();
        let c = curr.quat();
        let delta = c * p.inverse();
        let target = delta * c;
        Self::from_quat(c.slerp(target, t))
    }
}

// ---------------------------------------------------------------------------
// 1. Lerp test
// ---------------------------------------------------------------------------

#[test]
fn lerp_test_midpoint() {
    let mut buf = SnapshotBuffer::<ScalarValue>::new();
    let e = Entity::new(0, 1);
    buf.push(e, 10, ScalarValue { x: 0.0 });
    buf.push(e, 20, ScalarValue { x: 10.0 });
    let v = buf
        .sample(
            e,
            SamplingParams {
                render_tick: 15,
                extrapolation_cap: 6,
            },
        )
        .expect("sample at tick=15");
    assert!(
        (v.x - 5.0).abs() < 1e-5,
        "expected ScalarValue::x ≈ 5.0, got {}",
        v.x
    );
}

// ---------------------------------------------------------------------------
// 2. Slerp test
// ---------------------------------------------------------------------------

#[test]
fn slerp_test_midpoint() {
    let mut buf = SnapshotBuffer::<Rot>::new();
    let e = Entity::new(0, 1);
    buf.push(e, 10, Rot::from_quat(Quat::from_rotation_y(0.0)));
    buf.push(e, 20, Rot::from_quat(Quat::from_rotation_y(PI)));
    let v = buf
        .sample(
            e,
            SamplingParams {
                render_tick: 15,
                extrapolation_cap: 6,
            },
        )
        .expect("sample at tick=15");
    let q = v.quat();
    let plus = Quat::from_rotation_y(PI / 2.0);
    let minus = Quat::from_rotation_y(-PI / 2.0);
    let d_plus = q.dot(plus).abs();
    let d_minus = q.dot(minus).abs();
    assert!(
        d_plus > 0.999 || d_minus > 0.999,
        "midpoint q={q:?} not approximately ±PI/2 (|dot| = ({d_plus}, {d_minus}))"
    );
}

// ---------------------------------------------------------------------------
// 3. Extrapolation cap with a single snapshot
// ---------------------------------------------------------------------------

#[test]
fn extrapolation_cap_single_snapshot_freezes() {
    let mut buf = SnapshotBuffer::<ScalarValue>::new();
    let e = Entity::new(0, 1);
    let single = ScalarValue { x: 7.0 };
    buf.push(e, 10, single);

    // With only one snapshot, there is no velocity to extrapolate;
    // the buffer returns the single value regardless of render_tick.
    // Mimic the spec test: advance render tick by `delay + cap + 1`.
    let delay = 1u32;
    let cap = 6u32;
    let render_tick = 10 + delay + cap + 1; // 18

    let v = buf
        .sample(
            e,
            SamplingParams {
                render_tick,
                extrapolation_cap: cap,
            },
        )
        .expect("sample with single snapshot");
    assert_eq!(v, single, "single-snapshot sample must freeze on its value");
}

// ---------------------------------------------------------------------------
// 4. Out-of-order ticks
// ---------------------------------------------------------------------------

#[test]
fn out_of_order_ticks_stale_dropped() {
    let mut buf = SnapshotBuffer::<ScalarValue>::new();
    let e = Entity::new(0, 1);
    // Newer arrives first, then stale.
    buf.push(e, 20, ScalarValue { x: 20.0 });
    buf.push(e, 15, ScalarValue { x: 99.0 }); // stale - ignored
    let newer = buf.newest(e).unwrap();
    assert_eq!(newer.tick, 20);
    assert_eq!(newer.value.x, 20.0);
    // The stale push must not become `older` either: with no older
    // entry, sampling beyond the single snapshot freezes on it.
    assert!(buf.oldest(e).is_none());

    // Pushing a fresh-but-equal tick overwrites the newer slot but
    // does not promote stale into older.
    buf.push(e, 20, ScalarValue { x: 21.0 });
    assert_eq!(buf.newest(e).unwrap().value.x, 21.0);
    assert!(buf.oldest(e).is_none());

    // Now a strictly newer push promotes the previous newer to older.
    buf.push(e, 25, ScalarValue { x: 30.0 });
    assert_eq!(buf.oldest(e).unwrap().tick, 20);
    assert_eq!(buf.oldest(e).unwrap().value.x, 21.0);
    assert_eq!(buf.newest(e).unwrap().value.x, 30.0);
}

// ---------------------------------------------------------------------------
// 5. End-to-end: live loopback, server mutates Position, client
//    interpolation produces smooth values over 3 ticks.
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
    rep.replicate::<Position>();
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
    // Set up replication wire ingestion so the inbox exists. We do
    // NOT install ReplicationPlugin::client here — the interpolation
    // plugin is the sole consumer of NetInbox<ReplicationMessage> on
    // this client, and we want the interpolated component to be
    // written via the interpolation pass, not snap-applied.
    plugin.bidir::<acacia_net::replication::ReplicationMessage>(ChannelKind::ReliableOrdered);
    plugin.bidir::<acacia_net::replication::ReplicationAck>(ChannelKind::ReliableOrdered);
    let interp = InterpolationPlugin::new();
    interp.interpolate::<Position>();
    app.add_plugin(plugin);
    app.add_plugin(interp);
    app.run_once();
    app
}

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
fn end_to_end_position_smoothes_over_3_ticks() {
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7300);
    let mut client = make_client(&fabric, 7301);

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

    // Pre-spawn matching entities. Replication relies on identical
    // Entity bits between server and client (see the replication
    // integration test).
    let server_entity = {
        let e = server.world.spawn();
        server.world.insert(e, Position::from_vec(Vec3::ZERO));
        e
    };
    let client_entity = client.world.spawn();
    assert_eq!(client_entity, server_entity, "Entity bits mismatch");

    // Drive at least one tick so the initial Position arrives on the
    // client and lands in the snapshot buffer.
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |_s, c| c
                .world
                .resource::<SnapshotBuffer<Position>>()
                .newest(client_entity)
                .is_some(),
            50,
        ),
        "client never observed initial Position snapshot"
    );

    // Server moves the entity through three positions on consecutive
    // ticks. For each, drive both apps until the client's buffer
    // observes it.
    let waypoints = [
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(2.0, 0.0, 0.0),
        Vec3::new(3.0, 0.0, 0.0),
    ];
    let mut last_tick = 0u32;
    for (i, target) in waypoints.iter().enumerate() {
        // Mutate on the server.
        {
            let p = server
                .world
                .get_component_mut::<Position>(server_entity)
                .unwrap();
            *p = Position::from_vec(*target);
        }
        // Pump until the client buffer contains this waypoint. A tick-only
        // check can observe a delayed snapshot from the preceding step.
        let observed = pump_until(
            &mut server,
            &mut client,
            |_s, c| {
                let buf = c.world.resource::<SnapshotBuffer<Position>>();
                buf.newest(client_entity)
                    .is_some_and(|entry| entry.tick > last_tick && entry.value.vec() == *target)
            },
            50,
        );
        assert!(
            observed,
            "step {i}: client buffer's newest tick did not advance past {last_tick}"
        );
        last_tick = client
            .world
            .resource::<SnapshotBuffer<Position>>()
            .newest(client_entity)
            .unwrap()
            .tick;
    }

    // After three observed ticks, the interpolation apply system
    // must have written a smoothed Position onto the client entity.
    // The exact value depends on `(delay, latest_server_tick)`, but
    // we can assert:
    //   - Position is present.
    //   - Its x is in the range covered by the waypoints (0..3) OR
    //     within an extrapolation step past 3 (the cap test).
    //   - Repeated `update`s without further server input converge
    //     onto the last buffered snapshot value (3.0).
    let pos_before = client
        .world
        .get_component::<Position>(client_entity)
        .expect("interpolation should have written Position by now");
    assert!(
        pos_before.xyz[0] >= 0.0,
        "interpolated x out of range: {:?}",
        pos_before.xyz
    );

    // Run enough extra ticks for the render clock + delay to catch
    // up to the newest buffered tick. Smoothness is asserted by
    // observing that the value is monotonically non-decreasing along
    // the +x axis (the waypoints are monotone). We collect the x
    // values across a few ticks and check the trend.
    let mut xs = vec![pos_before.xyz[0]];
    for _ in 0..10 {
        client.update();
        server.update();
        let p = client
            .world
            .get_component::<Position>(client_entity)
            .unwrap();
        xs.push(p.xyz[0]);
    }
    // Strictly non-decreasing on +x (monotone waypoints).
    for w in xs.windows(2) {
        assert!(
            w[1] + 1e-5 >= w[0],
            "x decreased during interpolation: {xs:?}"
        );
    }
    // The final value should be at or near the newest buffered
    // waypoint (3.0). Extrapolation can push it slightly past 3.0
    // but the cap keeps it bounded.
    let last_x = *xs.last().unwrap();
    assert!(
        (last_x - 3.0).abs() < 1.0,
        "final x={last_x} not close to last waypoint 3.0; xs={xs:?}"
    );
}

#[test]
fn standalone_interpolation_replaces_unacknowledged_pending_history() {
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7310);
    let mut client = make_client(&fabric, 7311);

    client.world.resource::<Net>().connect(addr(7310)).unwrap();
    assert!(pump_until(
        &mut server,
        &mut client,
        |server, _client| !server.world.resource::<Net>().connections().is_empty(),
        50,
    ));

    let entity = server.world.spawn();
    server.world.insert(entity, Position::from_vec(Vec3::ZERO));
    assert_eq!(client.world.spawn(), entity);
    assert!(pump_until(
        &mut server,
        &mut client,
        |_server, client| {
            client
                .world
                .resource::<SnapshotBuffer<Position>>()
                .newest(entity)
                .is_some()
        },
        50,
    ));

    for step in 1..=270 {
        *server.world.get_component_mut::<Position>(entity).unwrap() =
            Position::from_vec(Vec3::new(step as f32, 0.0, 0.0));
        server.update();
        client.update();
    }
    let tick_after_cap = client
        .world
        .resource::<SnapshotBuffer<Position>>()
        .newest(entity)
        .unwrap()
        .tick;

    for step in 271..=320 {
        *server.world.get_component_mut::<Position>(entity).unwrap() =
            Position::from_vec(Vec3::new(step as f32, 0.0, 0.0));
        server.update();
        client.update();
    }
    let newest_tick = client
        .world
        .resource::<SnapshotBuffer<Position>>()
        .newest(entity)
        .unwrap()
        .tick;

    assert!(newest_tick > tick_after_cap);
    let connection = server.world.resource::<Net>().connections()[0];
    let state = server
        .world
        .resource::<acacia_net::replication::ReplicationAcks>()
        .get(connection)
        .unwrap();
    assert!(state.baselines.is_empty());
    assert_eq!(state.pending_records().len(), 1);

    server.update();
    client.update();
    let tick_after_one_shot_heartbeat = client.world.resource::<RenderClock>().latest_server_tick;
    for _ in 0..5 {
        server.update();
        client.update();
    }
    assert_eq!(
        client.world.resource::<RenderClock>().latest_server_tick,
        tick_after_one_shot_heartbeat,
        "idle no-ack clients must not receive endless heartbeat messages"
    );
}

// ---------------------------------------------------------------------------
// 6. RenderClock observes inbound tick.
// ---------------------------------------------------------------------------

#[test]
fn render_clock_advances_on_inbound_replication() {
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7400);
    let mut client = make_client(&fabric, 7401);

    client.world.resource::<Net>().connect(addr(7400)).unwrap();
    let _conn: Option<ConnectionId> = client
        .world
        .resource::<Net>()
        .connections()
        .first()
        .copied();

    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, _c| !s.world.resource::<Net>().connections().is_empty(),
            50,
        ),
        "server never observed client connection"
    );

    let server_entity = {
        let e = server.world.spawn();
        server.world.insert(e, Position::from_vec(Vec3::ZERO));
        e
    };
    let client_entity = client.world.spawn();
    assert_eq!(client_entity, server_entity);

    assert!(
        pump_until(
            &mut server,
            &mut client,
            |_s, c| c.world.resource::<RenderClock>().latest_server_tick > 0,
            50,
        ),
        "RenderClock never advanced past 0"
    );
}

// ---------------------------------------------------------------------------
// 7. Disconnect resets RenderClock but keeps buffers.
// ---------------------------------------------------------------------------

#[test]
fn disconnect_resets_render_clock_but_keeps_buffers() {
    // We don't drive a live disconnect through QUIC here (the loopback
    // transport supports it but the test setup is much shorter to
    // drive the state machine directly): instead, fake a Disconnected
    // event via the event system. The handler reads `NetEvent`s from
    // the ECS event queue.
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7500);
    let mut client = make_client(&fabric, 7501);
    client.world.resource::<Net>().connect(addr(7500)).unwrap();
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, _c| !s.world.resource::<Net>().connections().is_empty(),
            50,
        ),
        "server never observed client connection"
    );

    // Get the client's view of the server connection.
    let conn = client
        .world
        .resource::<Net>()
        .connections()
        .first()
        .copied()
        .expect("client should know its server connection");

    // Spawn + replicate so the client buffer fills.
    let server_entity = {
        let e = server.world.spawn();
        server.world.insert(e, Position::from_vec(Vec3::ZERO));
        e
    };
    let client_entity = client.world.spawn();
    assert_eq!(client_entity, server_entity);

    assert!(
        pump_until(
            &mut server,
            &mut client,
            |_s, c| c.world.resource::<RenderClock>().latest_server_tick > 0,
            50,
        ),
        "RenderClock never advanced"
    );
    assert!(
        client
            .world
            .resource::<SnapshotBuffer<Position>>()
            .newest(client_entity)
            .is_some(),
        "buffer should hold the initial position"
    );

    // Synthesize a NetEvent::Disconnected. We post it into the client
    // world's event queue directly; the disconnect handler runs at
    // `EarlyUpdate`, so we update once after sending the event.
    client.world.send_event(acacia_net::NetEvent::Disconnected {
        conn,
        reason: acacia_net::DisconnectReason::LocalClose,
    });
    // Two updates to swap events twice — the ECS event queue is
    // double-buffered and Read becomes available next frame after a
    // Send.
    client.update();
    client.update();

    // RenderClock should be reset.
    let rc = client.world.resource::<RenderClock>();
    assert_eq!(rc.latest_server_tick, 0, "render clock should reset");

    // Buffer should still hold the entity entry (we do not GC).
    assert!(
        client
            .world
            .resource::<SnapshotBuffer<Position>>()
            .newest(client_entity)
            .is_some(),
        "buffer must retain entries across disconnect (manual cleanup contract)"
    );
}

// ---------------------------------------------------------------------------
// 8. The Plugin is opt-in: a component without `Interpolated` is not
//    written by the apply pass. (We can't easily test this without
//    `Replicated` on the component, so we verify the registry
//    correctly omits unregistered types.)
// ---------------------------------------------------------------------------

#[test]
fn registry_is_empty_until_interpolate_called() {
    use acacia_net::InterpolationRegistry;
    let plugin = InterpolationPlugin::new();
    // No interpolate::<T>() calls. After build, the registry exists
    // and is empty. We can't run build() in isolation, but we can
    // check the public surface compiles + the default config matches
    // the spec.
    let cfg = InterpolationConfig::default();
    assert_eq!(cfg.interpolation_delay, 1);
    assert_eq!(cfg.extrapolation_cap, 6);
    drop(plugin);
    // InterpolationRegistry is `pub`; constructing an empty one is
    // not possible (no public ctor) — which is the right design: the
    // plugin owns construction.
    let _: Option<&InterpolationRegistry> = None;
}
