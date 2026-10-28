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
//! - `wire`: serde-defined wire types and the `ReplicatedTypeId` (xxh3 path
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
pub use input_progress::{network_input_ack, NetworkInputAck, ScriptInputProgress};
#[cfg(feature = "script-replication")]
pub mod network_clock;
#[cfg(feature = "script-replication")]
pub use network_clock::{network_time, NetworkClock, NetworkTime};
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
pub use applied::{clear_replication_applied, AppliedMessage, ReplicationApplied};
pub use bridge::{
    ReplicationBridgeBatch, ReplicationBridgeDisconnectLease, ReplicationBridgeError,
    ReplicationBridgeLease, ReplicationBridgeRole, ReplicationBridgeSession,
    ReplicationBridgeStatus, MAX_REPLICATION_BRIDGE_BATCHES,
    MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER, MAX_REPLICATION_BRIDGE_BYTES,
    MAX_REPLICATION_BRIDGE_BYTES_PER_PEER, MAX_REPLICATION_BRIDGE_DISCONNECT_REQUESTS,
    MAX_REPLICATION_BRIDGE_PEERS,
};
#[cfg(feature = "script-replication")]
pub use ecs_ir_client::{EcsIrClientApplyError, EcsIrClientReplication};
#[cfg(feature = "script-replication")]
pub use ecs_ir_ownership::EcsIrEntityOwner;
#[cfg(feature = "script-replication")]
pub use ecs_ir_runtime::{
    EcsIrReplicationPlugin, EcsIrReplicationStatus, ECS_IR_APPLY_SET, ECS_IR_EMIT_SET,
    MAX_ECS_IR_RUNTIME_ERROR_BYTES,
};
#[cfg(feature = "script-replication")]
pub use ecs_ir_server::{
    EcsIrServerEmission, EcsIrServerError, EcsIrServerPeerFailure, EcsIrServerReplication,
    MAX_ECS_IR_SERVER_SCRIPTS,
};
#[cfg(feature = "script-replication")]
pub use ecs_ir_wire::{
    decode_ecs_ir_message, encode_ecs_ir_message, EcsIrAck, EcsIrMessage, EcsIrScriptKey,
    EcsIrSnapshotBatch, EcsIrSnapshotTime, EcsIrWireError, MAX_SCRIPT_SNAPSHOTS_PER_BATCH,
};
pub use entity::{
    InboundEntityDomain, InboundEntityLeaseState, InboundEntityRelease, NetworkEntityAllocator,
    NetworkEntityError, NetworkEntityId, NetworkEntityMappings, NetworkEntityRegistry,
    NetworkEntityRegistryDomain, MAX_ACTIVE_NETWORK_ENTITIES, MAX_NETWORK_ENTITY_MAPPINGS,
    MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER, MAX_NETWORK_ENTITY_PEERS,
};
#[cfg(feature = "script-replication")]
pub use identity::{
    disconnect_network_peer, network_identity, set_network_owner, NetworkIdentity,
    NetworkIdentityError, NetworkScriptExt,
};
#[cfg(feature = "script-replication")]
pub use lookup::network_entity;
pub use plugin::{Replicated, ReplicationPlugin, ReplicationRole};
pub use registry::{ReplicatedTypeRecord, ReplicationRegistry};
#[cfg(feature = "script-replication")]
pub use schema::{
    PeerSchemaReadiness, SchemaGeneration, SchemaHandshakeError, ScriptReplicationSchema,
    ScriptSchemaAccept, ScriptSchemaDigest, ScriptSchemaHandshake, ScriptSchemaOffer,
    ScriptSchemaRow, ScriptSchemaRows, MAX_SCHEMA_HANDSHAKE_PEERS, MAX_SCRIPT_SCHEMA_ROWS,
};
#[cfg(feature = "script-replication")]
pub use script::{
    decode_script_snapshot, discover_script_replication_catalog, encode_script_snapshot,
    extract_script_snapshot, prepare_script_snapshot, DetachedScriptReferences,
    PreparedScriptApply, PreparedScriptReferenceApply, PreparedScriptStorageApply,
    ReplicatedRecordId, ScriptFieldRecord, ScriptFieldSchema, ScriptFieldStorage,
    ScriptRecordSchema, ScriptReferenceAttachment, ScriptReplicationCatalog,
    ScriptReplicationError, ScriptReplicationType, ScriptReplicationTypes, ScriptSnapshot,
    MAX_SCRIPT_FIELDS_PER_SNAPSHOT, MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES,
    MAX_SCRIPT_SNAPSHOT_BYTES,
};
#[cfg(feature = "script-replication")]
pub use script_commands::NetworkScriptCommands;
#[cfg(feature = "script-replication")]
pub use script_reference::{
    detach_script_reference_fields, resolve_script_reference_fields,
    resolve_script_reference_fields_in_transaction, NetworkReferenceApplyContext,
    NetworkReferenceId, NetworkReferenceMap, ScriptReferenceCompositionError,
    MAX_NETWORK_REFERENCES_PER_ENTITY, MAX_NETWORK_REFERENCE_ID, MAX_SCRIPT_REFERENCE_GRAPH_NODES,
    MAX_SCRIPT_REFERENCE_GRAPH_PAYLOAD_BYTES, MAX_SCRIPT_REFERENCE_ROOT_OCCURRENCES,
    SCRIPT_REFERENCE_GRAPH_LIMITS,
};
pub use systems::ReplicationBudgets;
pub use ticks::{ReplicationClock, ReplicationTicks};
pub use wire::{
    ComponentRemoval, DeltaEntry, ReplicatedTypeId, ReplicationAck, ReplicationMessage,
    MAX_COMPONENT_REMOVALS_PER_MESSAGE, MAX_REPLICATION_ENTRIES_PER_MESSAGE,
    MAX_STRUCTURAL_ENTITIES_PER_MESSAGE,
};

#[cfg(feature = "script-replication")]
pub(crate) mod script_state;

#[cfg(feature = "script-replication")]
pub(crate) mod script_interpolation;
