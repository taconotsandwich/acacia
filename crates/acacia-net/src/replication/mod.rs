//! Replication: ECS component state mirroring over the network.
//!
//! See the design notes §replication (lines 487-535).
//!
//! Public surface:
//! - `#[derive(Replicated)]` proc macro (re-exported from
//!   `acacia-net-derive`). Generates per-field diff/apply on a component.
//! - `ReplicationPlugin::server(&plugin) / ::client(&plugin)`. Composes onto
//!   a `NetPlugin` to install the replication wire types, per-slot tick
//!   storage, registry, and `net_sync` / `net_apply` systems.
//! - `Replicated` trait: implemented by the derive. Users don't usually
//!   touch it directly.
//! - `ReplicationMessage` / `ReplicationAck` wire types.
//!
//! Internals:
//! - `wire`: serde-defined wire types and the `ReplicatedTypeId` (xxh3 path
//!   hash, parallel to `MessageTypeId`).
//! - `ticks`: per-slot replication tick column. The per-archetype upgrade
//!   anticipated by the design notes; specified in this module per
//!   the design notes.
//! - `acks`: per-connection baseline + ack state on the server, plus a
//!   client-side cursor that drives ack emission.
//! - `registry`: type-erased replicated-type metadata (encode/decode/apply
//!   closures) so `net_sync` can iterate without being generic.
//! - `systems`: the exclusive systems that run inside the `net_sync` system
//!   set inside `LateUpdate`.

pub mod acks;
pub mod applied;
pub mod plugin;
pub mod registry;
pub mod systems;
pub mod ticks;
pub mod wire;

pub use acks::{ClientAckCursor, ConnectionAckState, ReplicationAcks};
pub use applied::{clear_replication_applied, AppliedMessage, ReplicationApplied};
pub use plugin::{Replicated, ReplicationPlugin, ReplicationRole};
pub use registry::{ReplicatedTypeRecord, ReplicationRegistry};
pub use ticks::{ReplicationClock, ReplicationTicks, TickColumn};
pub use wire::{DeltaEntry, ReplicatedTypeId, ReplicationAck, ReplicationMessage};
