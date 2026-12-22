//! A server clamps an owned component before replication sends it.
//!
//! These use typed components because a `NetworkValidator` reads its component by the id of its
//! Rust type, and a script's column has an id of its own.

use std::net::SocketAddr;

use acacia_app::App;
use acacia_core::Entity;
use acacia_ecs::Component;
use acacia_net::core::plugin::TransportChoice;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::replication::{NetworkEntityMappings, NetworkEntityRegistry, ReplicationPlugin};
use acacia_net::{
    NetPlugin, NetSession, NetworkValidator, Replicated, ValidationCtx, ValidatorRegistry, ViolationKind,
};
use serde::{Deserialize, Serialize};

use super::*;

/// A velocity that is both replicated and validated, which no engine component is.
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
    fn validate(&self, _prev: &Self, _dt: f32, ctx: &ValidationCtx<'_>) -> Result<(), ViolationKind> {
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

fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

/// Tick both apps until a condition holds.
fn pump_until(a: &mut App, b: &mut App, mut cond: impl FnMut(&App, &App) -> bool, max_iters: usize) -> bool {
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
    let network_id = server.world.resource::<NetworkEntityRegistry>().id_for(server_entity)?;
    let peer = client.world.resource::<NetSession>().connections().into_iter().next()?;
    client
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(peer, network_id)
}

fn build_client_rep_velocity(fabric: &LoopbackFabric, port: u16) -> App {
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(port),
        })
        .same_thread();
    let rep = ReplicationPlugin::client(&plugin);
    rep.replicate::<ReplicatedVelocity>();
    app.add_plugin(plugin);
    app.add_plugin(rep);
    app.run_once();
    app
}

fn build_server_auth_rep(fabric: &LoopbackFabric, port: u16) -> App {
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(port),
        })
        .same_thread();
    let rep = ReplicationPlugin::server(&plugin);
    rep.replicate::<ReplicatedVelocity>();
    let auth = AuthorityPlugin::new().with_max_velocity(100.0);
    app.add_plugin(plugin);
    // Canonical order: authority -> replication
    app.add_plugin(auth);
    app.add_plugin(rep);
    // Register the custom validator on top of the defaults.
    app.world
        .resource_mut::<ValidatorRegistry>()
        .register::<ReplicatedVelocity>();
    app.world
        .resource::<NetSession>()
        .start_server(addr(port))
        .expect("start server");
    app.run_once();
    app
}

#[test]
fn authority_clamped_value_replicates_not_raw() {
    let fabric = LoopbackFabric::new();
    let mut server = build_server_auth_rep(&fabric, 8030);
    let mut client = build_client_rep_velocity(&fabric, 8031);

    client.world.resource::<NetSession>().connect(addr(8030)).unwrap();
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, _c| !s.world.resource::<NetSession>().connections().is_empty(),
            50
        ),
        "no connection"
    );

    let conn = *server.world.resource::<NetSession>().connections().first().unwrap();

    // Spawn an owned entity with starting Velocity at zero.
    let server_entity = server.world.spawn();
    server.world.insert(server_entity, NetworkOwner(conn));
    server
        .world
        .insert(server_entity, ReplicatedVelocity::from_vec(Vec3::ZERO));

    // Tick once to seed the authority baseline and replicate Velocity(0).
    server.update();
    client.update();

    // Verify the client received the initial zero.
    let observed_initial = pump_until(
        &mut server,
        &mut client,
        |s, c| {
            mapped_client_entity(s, c, server_entity)
                .is_some_and(|entity| c.world.get_component::<ReplicatedVelocity>(entity).is_some())
        },
        50,
    );
    assert!(observed_initial, "client never received initial Velocity");
    let client_entity = mapped_client_entity(&server, &client, server_entity).unwrap();

    // Cheater: set Velocity to a magnitude WAY above max_velocity (100).
    server
        .world
        .insert(server_entity, ReplicatedVelocity::from_vec(Vec3::new(1000.0, 0.0, 0.0)));
    // Drive enough ticks for: (a) authority to clamp in LateUpdate, (b)
    // replication to ship the clamped value.
    for _ in 0..20 {
        server.update();
        client.update();
    }

    // The server-side value is clamped.
    let server_v = server.world.get_component::<ReplicatedVelocity>(server_entity).unwrap();
    let server_mag = server_v.vec().length();
    assert!(
        server_mag <= 100.001,
        "server-side velocity not clamped: |v|={server_mag}"
    );

    // And the client sees the CLAMPED value, not 1000.
    let client_v = client.world.get_component::<ReplicatedVelocity>(client_entity).unwrap();
    let client_mag = client_v.vec().length();
    assert!(
        client_mag <= 100.001,
        "client-side velocity not clamped: |v|={client_mag} (must be the clamped server value)"
    );
    assert!(
        (client_v.vec().x - server_v.vec().x).abs() < 0.001,
        "client velocity {:?} should match server clamped {:?}",
        client_v.vec(),
        server_v.vec()
    );
}
