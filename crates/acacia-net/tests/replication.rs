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
use acacia_core::{ComponentTypeId, Resource};
use acacia_ecs::{Component, Phase, World};
use acacia_net::core::plugin::TransportChoice;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::replication::{
    ConnectionAckState, NetworkEntityId, NetworkEntityMappings, NetworkEntityRegistry,
    Replicated as ReplicatedTrait, ReplicationAcks, ReplicationApplied, ReplicationBudgets,
    ReplicationMessage, ReplicationPlugin, ReplicationTicks,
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

#[derive(Debug, Clone, Copy, Component)]
struct StructuralMarker;

#[derive(Debug, Clone, PartialEq, Component, Replicated, Serialize, Deserialize)]
#[replicated(version = 3)]
struct VersionedReplicated {
    value: u32,
}

// ---------------------------------------------------------------------------
// 1) Snapshot test: lock the wire format of a canonical Health delta.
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
    rep.replicate::<VersionedReplicated>();
    app.add_plugin(plugin);
    app.add_plugin(rep);
    app.world
        .resource::<Net>()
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
    let rep = ReplicationPlugin::client(&plugin);
    rep.replicate::<Health>();
    rep.replicate::<VersionedReplicated>();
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

#[derive(Default)]
struct ReplicationTraffic {
    entries: usize,
    full_entries: usize,
    max_entries_per_message: usize,
}

impl Resource for ReplicationTraffic {}

fn count_replication_traffic(world: &mut World) {
    let (entries, full_entries, max_entries_per_message) = {
        let applied = world.resource::<ReplicationApplied>();
        let entries: usize = applied
            .iter()
            .map(|message| message.message.entries.len())
            .sum();
        let full_entries = applied
            .iter()
            .flat_map(|message| &message.message.entries)
            .filter(|entry| entry.full)
            .count();
        let max_entries_per_message = applied
            .iter()
            .map(|message| message.message.entries.len())
            .max()
            .unwrap_or(0);
        (entries, full_entries, max_entries_per_message)
    };
    let traffic = world.resource_mut::<ReplicationTraffic>();
    traffic.entries += entries;
    traffic.full_entries += full_entries;
    traffic.max_entries_per_message = traffic.max_entries_per_message.max(max_entries_per_message);
}

fn instrument_replication_traffic(client: &mut App) {
    client.world.insert_resource(ReplicationTraffic::default());
    client.add_exclusive_system_to_set(
        Phase::Update,
        "replication_traffic",
        count_replication_traffic,
    );
    client
        .schedule
        .configure_set_order(Phase::Update, "net_sync", "replication_traffic");
}

fn mapped_client_entity(
    server: &App,
    client: &App,
    server_entity: acacia_core::Entity,
) -> Option<acacia_core::Entity> {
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

#[path = "replication/admission.rs"]
mod admission;
#[path = "replication/batching.rs"]
mod batching;
#[path = "replication/derive.rs"]
mod derive;
#[path = "replication/lifecycle.rs"]
mod lifecycle;
#[path = "replication/wire_perf.rs"]
mod wire_perf;
