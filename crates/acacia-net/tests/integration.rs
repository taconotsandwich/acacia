//! W6 cross-module integration tests.
//!
//! These tests verify that the six W4/W5 modules compose correctly under
//! load with the W6-shipped integration plumbing:
//!
//! 1. `replication + interest`: relevancy gates the deltas the server
//!    ships per-connection. Moving an entity into the interest radius
//!    flips it from invisible to visible.
//!
//! 2. `replication + interpolation`: with `ReplicationPlugin::client`
//!    AND `InterpolationPlugin` installed together, the W6
//!    `ReplicationApplied` fan-out lets both consume the same wire
//!    stream. Server mutates `Position` at ticks 10/20/30, client
//!    interpolation produces smooth values.
//!
//! 3. `replication + authority`: a `NetworkOwner`-validated `Velocity`
//!    is clamped server-side; the *clamped* value (not the user-
//!    submitted raw) is what reaches the client via replication.
//!
//! 4. `prediction + replication post-bridge`: with the W6 bridge
//!    installed, the client's prediction reconciles from the latest
//!    applied `ReplicationMessage` for the predicted entity.
//!
//! 5. `disconnect cascade`: per-module state for a departed client is
//!    dropped across replication acks, interest sets, authority
//!    baselines, and interpolation render clock.

#![cfg(all(
    feature = "authority",
    feature = "interest",
    feature = "replication",
    feature = "interpolation",
    feature = "prediction",
    feature = "rpc"
))]

use std::net::SocketAddr;

use acacia_app::App;
use acacia_core::Entity;
use acacia_ecs::{Component, World};
use acacia_net::authority::{AuthorityPlugin, NetworkOwner};
use acacia_net::core::plugin::TransportChoice;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::interest::{InterestConfig, InterestPlugin, InterestTracker};
use acacia_net::interpolation::{InterpolationPlugin, RenderClock, SnapshotBuffer};
use acacia_net::prediction::{
    Predicted, PredictedState, PredictionPlugin, PredictionReplicationBridge,
};
use acacia_net::replication::{
    InboundEntityDomain, NetworkEntityId, NetworkEntityMappings, NetworkEntityRegistry,
    ReplicationAcks, ReplicationApplied, ReplicationClock, ReplicationPlugin,
};
use acacia_net::{
    Interpolated, Net, NetPlugin, NetworkValidator, Replicated, ValidationBaseline, ValidationCtx,
    ValidatorRegistry, ViolationKind,
};
use glam::Vec3;
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

/// Tick both apps until a condition holds.
fn pump_until(
    a: &mut App,
    b: &mut App,
    mut cond: impl FnMut(&App, &App) -> bool,
    max_iters: usize,
) -> bool {
    for _ in 0..max_iters {
        a.update();
        b.update();
        if cond(a, b) {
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
        .resource::<Net>()
        .connections()
        .into_iter()
        .next()?;
    client
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(peer, network_id)
}

// Shared test components
#[derive(Debug, Clone, Copy, PartialEq, Component, Replicated, Serialize, Deserialize)]
struct Health {
    current: f32,
    max: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Component, Replicated, Serialize, Deserialize)]
struct Position {
    xyz: [f32; 3],
}

impl Position {
    fn from_vec(v: Vec3) -> Self {
        Self {
            xyz: [v.x, v.y, v.z],
        }
    }
    fn vec(&self) -> Vec3 {
        Vec3::new(self.xyz[0], self.xyz[1], self.xyz[2])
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

/// Test-local Velocity with both `Replicated` derive AND a custom
/// `NetworkValidator` impl that clamps magnitude. Mirrors authority's
/// `Velocity` semantics but adds replication/serde. This is the W6
/// answer to the W4.5 review item #5 "Health and Velocity defined
/// twice" — game code is expected to provide its own components that
/// satisfy both bounds, since authority's components don't ship with
/// `Replicated`.
#[derive(Debug, Clone, Copy, PartialEq, Component, Replicated, Serialize, Deserialize)]
struct ReplicatedVelocity {
    linear: [f32; 3],
}

impl ReplicatedVelocity {
    fn from_vec(v: Vec3) -> Self {
        Self {
            linear: [v.x, v.y, v.z],
        }
    }
    fn vec(&self) -> Vec3 {
        Vec3::new(self.linear[0], self.linear[1], self.linear[2])
    }
}

impl NetworkValidator for ReplicatedVelocity {
    fn validate(
        &self,
        _prev: &Self,
        _dt: f32,
        ctx: &ValidationCtx<'_>,
    ) -> Result<(), ViolationKind> {
        if self.vec().length() > ctx.max_velocity {
            Err(ViolationKind::OverSpeed)
        } else {
            Ok(())
        }
    }

    fn clamp(&self, _prev: &Self, ctx: &ValidationCtx<'_>) -> Self {
        let v = self.vec();
        let mag = v.length();
        if mag > ctx.max_velocity && mag > 0.0 {
            Self::from_vec(v * (ctx.max_velocity / mag))
        } else {
            *self
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct PlayerState {
    x: i32,
}

impl acacia_net::NetMessage for PlayerState {
    fn type_id() -> acacia_net::MessageTypeId {
        acacia_net::MessageTypeId::from_path("test::w6", "PlayerState", 0)
    }

    fn type_name() -> &'static str {
        "PlayerState"
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct PlayerInput {
    dx: i32,
}

impl acacia_net::NetMessage for PlayerInput {
    fn type_id() -> acacia_net::MessageTypeId {
        acacia_net::MessageTypeId::from_path("test::w6", "PlayerInput", 0)
    }

    fn type_name() -> &'static str {
        "PlayerInput"
    }
}

impl Predicted for PlayerState {
    type Input = PlayerInput;

    fn apply_input(state: &mut Self, input: &Self::Input, _dt: f32) {
        state.x = state.x.wrapping_add(input.dx);
    }
}

#[path = "integration/authority_prediction.rs"]
mod authority_prediction;
#[path = "integration/disconnect.rs"]
mod disconnect;
#[path = "integration/interest.rs"]
mod interest;
#[path = "integration/interpolation.rs"]
mod interpolation;
