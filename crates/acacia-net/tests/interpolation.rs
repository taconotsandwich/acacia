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
use acacia_net::replication::{NetworkEntityMappings, NetworkEntityRegistry, ReplicationPlugin};
use acacia_net::{
    ChannelKind, ConnectionId, Interpolated, InterpolationConfig, InterpolationPlugin, NetPlugin,
    NetworkSession, RenderClock, Replicated, SnapshotBuffer,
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
    app.world
        .resource::<NetworkSession>()
        .start_server(addr(port))
        .expect("start server");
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

fn mapped_client_entity(server: &App, client: &App, server_entity: Entity) -> Option<Entity> {
    let network_id = server
        .world
        .resource::<NetworkEntityRegistry>()
        .id_for(server_entity)?;
    let peer = client
        .world
        .resource::<NetworkSession>()
        .connections()
        .into_iter()
        .next()?;
    client
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(peer, network_id)
}

#[path = "interpolation/buffer.rs"]
mod buffer;
#[path = "interpolation/lifecycle.rs"]
mod lifecycle;
#[path = "interpolation/runtime.rs"]
mod runtime;
