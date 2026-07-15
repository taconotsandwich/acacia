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

#[derive(Default)]
struct ReplicationTraffic {
    entries: usize,
    full_entries: usize,
    max_entries_per_message: usize,
}

impl Resource for ReplicationTraffic {}

#[path = "replication/acks.rs"]
mod acks;
#[path = "replication/budget.rs"]
mod budget;
#[path = "replication/convergence.rs"]
mod convergence;
#[path = "replication/derive.rs"]
mod derive;
#[path = "replication/lifecycle.rs"]
mod lifecycle;
#[path = "replication/stress.rs"]
mod stress;
#[path = "replication/support.rs"]
mod support;
#[path = "replication/wire_cache.rs"]
mod wire_cache;

use support::*;
