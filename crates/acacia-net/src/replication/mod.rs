//! Replication: ECS component state mirroring over the network.
//!
//! See the design notes §replication (lines 487-535).
//!
//! Public surface:
//! - `#[derive(Replicated)]` proc macro (re-exported from
//!   `acacia-net-derive`). Generates per-field diff/apply on a component.
//! - `ReplicationPlugin::server(&plugin) / ::client(&plugin)`. Composes onto
//!   a `NetPlugin` to install the replication wire types, per-entity tick
//!   storage, registry, and `net_sync` / `net_apply` systems.
//! - `Replicated` trait: implemented by the derive. Users don't usually
//!   touch it directly.
//! - `ReplicationMessage` / `ReplicationAck` wire types.
//!
//! Internals:
//! - `wire`: serde-defined wire types and the `ReplicatedTypeId` (xxh64 path
//!   hash, parallel to `MessageTypeId`).
//! - `ticks`: entity-stable replication ticks that survive archetype moves.
//! - `acks`: per-connection baseline + ack state on the server, plus a
//!   client-side cursor that drives ack emission.
//! - `registry`: type-erased replicated-type metadata (encode/decode/apply
//!   closures) so `net_sync` can iterate without being generic.
//! - `systems`: the exclusive systems that run inside the `net_sync` system
//!   set inside `LateUpdate`.

pub mod acks;
pub mod applied;
pub mod bridge;
#[cfg(feature = "script-replication")]
pub mod ecs_ir_client;
#[cfg(feature = "script-replication")]
pub mod ecs_ir_ownership;
#[cfg(feature = "script-replication")]
pub mod ecs_ir_runtime;
#[cfg(feature = "script-replication")]
pub mod ecs_ir_server;
#[cfg(feature = "script-replication")]
pub mod ecs_ir_wire;
pub mod entity;
#[cfg(feature = "script-replication")]
pub mod identity;
#[cfg(feature = "script-replication")]
pub mod input_progress;
#[cfg(feature = "script-replication")]
mod lookup;
#[cfg(feature = "script-replication")]
pub(crate) mod native_transport;
#[cfg(feature = "script-replication")]
pub use input_progress::{NetworkInputAck, ScriptInputProgress, network_input_ack};
#[cfg(feature = "script-replication")]
pub mod network_clock;
#[cfg(feature = "script-replication")]
pub use network_clock::{NetworkClock, NetworkTime, network_time};
pub mod plugin;
pub mod registry;
#[cfg(feature = "script-replication")]
pub mod schema;
#[cfg(feature = "script-replication")]
pub mod script;
#[cfg(feature = "script-replication")]
mod script_commands;
#[cfg(feature = "script-replication")]
pub mod script_reference;
pub mod systems;
pub mod ticks;
pub mod wire;

pub use acks::{ClientAckCursor, ConnectionAckState, ReplicationAcks};
pub use applied::{AppliedMessage, ReplicationApplied, clear_replication_applied};
pub use bridge::{
    MAX_REPLICATION_BRIDGE_BATCHES, MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER,
    MAX_REPLICATION_BRIDGE_BYTES, MAX_REPLICATION_BRIDGE_BYTES_PER_PEER,
    MAX_REPLICATION_BRIDGE_DISCONNECT_REQUESTS, MAX_REPLICATION_BRIDGE_PEERS,
    ReplicationBridgeBatch, ReplicationBridgeDisconnectLease, ReplicationBridgeError,
    ReplicationBridgeLease, ReplicationBridgeRole, ReplicationBridgeSession,
    ReplicationBridgeStatus,
};
#[cfg(feature = "script-replication")]
pub use ecs_ir_client::{EcsIrClientApplyError, EcsIrClientReplication};
#[cfg(feature = "script-replication")]
pub use ecs_ir_ownership::EcsIrEntityOwner;
#[cfg(feature = "script-replication")]
pub use ecs_ir_runtime::{
    ECS_IR_APPLY_SET, ECS_IR_EMIT_SET, EcsIrReplicationPlugin, EcsIrReplicationStatus,
    MAX_ECS_IR_RUNTIME_ERROR_BYTES,
};
#[cfg(feature = "script-replication")]
pub use ecs_ir_server::{
    EcsIrServerEmission, EcsIrServerError, EcsIrServerPeerFailure, EcsIrServerReplication,
    MAX_ECS_IR_SERVER_SCRIPTS,
};
#[cfg(feature = "script-replication")]
pub use ecs_ir_wire::{
    EcsIrAck, EcsIrMessage, EcsIrScriptKey, EcsIrSnapshotBatch, EcsIrSnapshotTime, EcsIrWireError,
    MAX_SCRIPT_SNAPSHOTS_PER_BATCH, decode_ecs_ir_message, encode_ecs_ir_message,
};
pub use entity::{
    InboundEntityDomain, InboundEntityLeaseState, InboundEntityRelease,
    MAX_ACTIVE_NETWORK_ENTITIES, MAX_NETWORK_ENTITY_MAPPINGS, MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER,
    MAX_NETWORK_ENTITY_PEERS, NetworkEntityAllocator, NetworkEntityError, NetworkEntityId,
    NetworkEntityMappings, NetworkEntityRegistry, NetworkEntityRegistryDomain,
};
#[cfg(feature = "script-replication")]
pub use identity::{
    NetworkIdentity, NetworkIdentityError, NetworkScriptExt, disconnect_network_peer,
    network_identity, set_network_owner,
};
#[cfg(feature = "script-replication")]
pub use lookup::network_entity;
pub use plugin::{Replicated, ReplicationPlugin, ReplicationRole};
pub use registry::{ReplicatedTypeRecord, ReplicationRegistry};
#[cfg(feature = "script-replication")]
pub use schema::{
    MAX_SCHEMA_HANDSHAKE_PEERS, MAX_SCRIPT_SCHEMA_ROWS, PeerSchemaReadiness, SchemaGeneration,
    SchemaHandshakeError, ScriptReplicationSchema, ScriptSchemaAccept, ScriptSchemaDigest,
    ScriptSchemaHandshake, ScriptSchemaOffer, ScriptSchemaRow, ScriptSchemaRows,
};
#[cfg(feature = "script-replication")]
pub use script::{
    DetachedScriptReferences, MAX_SCRIPT_FIELDS_PER_SNAPSHOT,
    MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES, MAX_SCRIPT_SNAPSHOT_BYTES, PreparedScriptApply,
    PreparedScriptReferenceApply, PreparedScriptStorageApply, ReplicatedRecordId,
    ScriptFieldRecord, ScriptFieldSchema, ScriptFieldStorage, ScriptRecordSchema,
    ScriptReferenceAttachment, ScriptReplicationCatalog, ScriptReplicationError,
    ScriptReplicationType, ScriptReplicationTypes, ScriptSnapshot, decode_script_snapshot,
    discover_script_replication_catalog, encode_script_snapshot, extract_script_snapshot,
    prepare_script_snapshot,
};
#[cfg(feature = "script-replication")]
pub use script_commands::NetworkScriptCommands;
#[cfg(feature = "script-replication")]
pub use script_reference::{
    MAX_NETWORK_REFERENCE_ID, MAX_NETWORK_REFERENCES_PER_ENTITY, MAX_SCRIPT_REFERENCE_GRAPH_NODES,
    MAX_SCRIPT_REFERENCE_GRAPH_PAYLOAD_BYTES, MAX_SCRIPT_REFERENCE_ROOT_OCCURRENCES,
    NetworkReferenceApplyContext, NetworkReferenceId, NetworkReferenceMap,
    SCRIPT_REFERENCE_GRAPH_LIMITS, ScriptReferenceCompositionError, detach_script_reference_fields,
    resolve_script_reference_fields, resolve_script_reference_fields_in_transaction,
};
pub use systems::ReplicationBudgets;
pub use ticks::{ReplicationClock, ReplicationTicks};
pub use wire::{
    ComponentRemoval, DeltaEntry, MAX_COMPONENT_REMOVALS_PER_MESSAGE,
    MAX_REPLICATION_ENTRIES_PER_MESSAGE, MAX_STRUCTURAL_ENTITIES_PER_MESSAGE, ReplicatedTypeId,
    ReplicationAck, ReplicationMessage,
};

#[cfg(feature = "script-replication")]
pub(crate) mod script_state;

#[cfg(feature = "script-replication")]
pub(crate) mod script_interpolation;
