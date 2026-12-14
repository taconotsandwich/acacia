//! Integration tests for the `replication/` module.
//!
//! Covers:
//!   1. `Replicated` derive snapshot test (lock the wire format for a
//!      canonical `Health { current: 100.0, max: 100.0 }`).
//!   2. Round-trip property test (encode delta, decode, apply, equal).
//!   3. End-to-end: server mutates Health.current to 50.0, client observes
//!      within 1 tick of mutation.
//!   4. Ack progression: server holds baseline at tick N, advances on ack N.
//!
//! All network tests use the in-memory loopback transport so they finish in
//! well under a second.

use std::net::SocketAddr;

use acacia_app::App;
use acacia_core::{ComponentTypeId, Resource};
use acacia_ecs::{Component, Phase, World};
use acacia_net::core::plugin::TransportChoice;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::replication::{
    ConnectionAckState, NetworkEntityId, NetworkEntityMappings, NetworkEntityRegistry, Replicated as ReplicatedTrait,
    ReplicationAcks, ReplicationApplied, ReplicationBudgets, ReplicationMessage, ReplicationPlugin, ReplicationTicks,
};
use acacia_net::{ConnectionId, NetPlugin, NetworkSession, Replicated};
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
struct SecondaryState {
    value: u32,
}

#[derive(Default)]
struct ReplicationTraffic {
    entries: usize,
    full_entries: usize,
    max_entries_per_message: usize,
}

impl Resource for ReplicationTraffic {}

mod acks;
mod budget;
mod convergence;
mod derive;
mod lifecycle;
mod loopback_boundary;
mod stress;
mod support;
mod wire_cache;

use support::*;

#[test]
fn one_tick_loopback_replication_applies_single_delta_and_quiesces() {
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 7190);
    let mut client = make_client(&fabric, 7191);
    instrument_replication_traffic(&mut client);

    client.world.resource::<NetworkSession>().connect(addr(7190)).unwrap();
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, _c| !s.world.resource::<NetworkSession>().connections().is_empty(),
            50,
        ),
        "server never accepted client connection"
    );

    let entity = server.world.spawn();
    server.world.insert(
        entity,
        Health {
            current: 100.0,
            max: 100.0,
        },
    );
    assert!(
        pump_until(
            &mut server,
            &mut client,
            |s, c| {
                mapped_client_entity(s, c, entity)
                    .and_then(|e| c.world.get_component::<Health>(e))
                    .is_some()
            },
            20,
        ),
        "initial entity spawn did not replicate"
    );
    // Flush baseline ack so the mutated tick sends only the single delta.
    server.update();
    client.update();
    let (entries_before, full_before) = {
        let traffic = client.world.resource::<ReplicationTraffic>();
        (traffic.entries, traffic.full_entries)
    };

    server.world.get_component_mut::<Health>(entity).unwrap().current = 42.5;
    server.update();
    client.update();

    {
        let traffic = client.world.resource::<ReplicationTraffic>();
        assert_eq!(traffic.entries - entries_before, 1, "expected 1 delta entry in 1 pump");
        assert_eq!(
            traffic.full_entries, full_before,
            "delta pump must not resend full snapshot"
        );
    }
    let client_entity = mapped_client_entity(&server, &client, entity).expect("mapped client entity");
    {
        let replicated = client.world.get_component::<Health>(client_entity).unwrap();
        assert_eq!(replicated.current.to_bits(), 42.5_f32.to_bits());
        assert_eq!(replicated.max.to_bits(), 100.0_f32.to_bits());
    }

    let entries_after_delta = client.world.resource::<ReplicationTraffic>().entries;
    server.update();
    client.update();
    assert_eq!(
        client.world.resource::<ReplicationTraffic>().entries,
        entries_after_delta,
        "loopback replication should quiesce without further delta"
    );
}
