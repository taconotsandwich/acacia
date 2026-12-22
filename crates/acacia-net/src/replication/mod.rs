//! Replication of script state over the network.
//!
//! [`EcsIrReplicationPlugin`] is the way in: the server sends the replicated
//! fields of Rust and C# scripts, clients apply them, and both run over a
//! `NetPlugin` session. It needs the `script-replication` feature.
//!
//! - `ecs_ir_runtime`: the plugin, its system sets and the per-frame work of
//!   both roles.
//! - `ecs_ir_server`: what each client has confirmed, and the snapshots that
//!   bring it up to date.
//! - `ecs_ir_client`: snapshots prepared, checked and applied as one step.
//! - `ecs_ir_wire`: the messages between them and their limits.
//! - `schema`, `script`, `script_reference`: the script types both sides
//!   agree on, their field values and the references in them.
//! - `entity`: network identities, and which local entity stands for each.
//! - `bridge`, `native_transport`: the bounded queues between replication and
//!   a transport, and the native transport on the other end.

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
#[cfg(feature = "script-replication")]
pub mod schema;
#[cfg(feature = "script-replication")]
pub mod script;
#[cfg(feature = "script-replication")]
mod script_commands;
#[cfg(feature = "script-replication")]
pub mod script_reference;

pub use bridge::{
    MAX_REPLICATION_BRIDGE_BATCHES, MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER, MAX_REPLICATION_BRIDGE_BYTES,
    MAX_REPLICATION_BRIDGE_BYTES_PER_PEER, MAX_REPLICATION_BRIDGE_DISCONNECT_REQUESTS, MAX_REPLICATION_BRIDGE_PEERS,
    ReplicationBridgeBatch, ReplicationBridgeDisconnectLease, ReplicationBridgeError, ReplicationBridgeLease,
    ReplicationBridgeSession, ReplicationBridgeStatus,
};
#[cfg(feature = "script-replication")]
pub use ecs_ir_client::{EcsIrClientApplyError, EcsIrClientReplication};
#[cfg(feature = "script-replication")]
pub use ecs_ir_ownership::EcsIrEntityOwner;
#[cfg(feature = "script-replication")]
pub use ecs_ir_runtime::{
    ECS_IR_APPLY_SET, ECS_IR_EMIT_SET, EcsIrReplicationPlugin, EcsIrReplicationStatus, MAX_ECS_IR_RUNTIME_ERROR_BYTES,
};
#[cfg(feature = "script-replication")]
pub use ecs_ir_server::{
    EcsIrServerEmission, EcsIrServerError, EcsIrServerPeerFailure, EcsIrServerReplication, MAX_ECS_IR_SERVER_SCRIPTS,
};
#[cfg(feature = "script-replication")]
pub use ecs_ir_wire::{
    EcsIrAck, EcsIrMessage, EcsIrScriptKey, EcsIrSnapshotBatch, EcsIrSnapshotTime, EcsIrWireError,
    MAX_SCRIPT_SNAPSHOTS_PER_BATCH, MAX_STRUCTURAL_ENTITIES_PER_MESSAGE, decode_ecs_ir_message, encode_ecs_ir_message,
};
pub use entity::{
    InboundEntityDomain, InboundEntityLeaseState, InboundEntityRelease, MAX_ACTIVE_NETWORK_ENTITIES,
    MAX_NETWORK_ENTITY_MAPPINGS, MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER, MAX_NETWORK_ENTITY_PEERS,
    NetworkEntityAllocator, NetworkEntityError, NetworkEntityId, NetworkEntityMappings, NetworkEntityRegistry,
    NetworkEntityRegistryDomain,
};
#[cfg(feature = "script-replication")]
pub use identity::{
    NetworkIdentity, NetworkIdentityError, NetworkScriptExt, disconnect_network_peer, network_identity,
    set_network_owner,
};
#[cfg(feature = "script-replication")]
pub use lookup::network_entity;
#[cfg(feature = "script-replication")]
pub use schema::{
    MAX_SCHEMA_HANDSHAKE_PEERS, MAX_SCRIPT_SCHEMA_ROWS, PeerSchemaReadiness, SchemaGeneration, SchemaHandshakeError,
    ScriptReplicationSchema, ScriptSchemaAccept, ScriptSchemaDigest, ScriptSchemaHandshake, ScriptSchemaOffer,
    ScriptSchemaRow, ScriptSchemaRows,
};
#[cfg(feature = "script-replication")]
pub use script::{
    DetachedScriptReferences, MAX_SCRIPT_FIELDS_PER_SNAPSHOT, MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES,
    MAX_SCRIPT_SNAPSHOT_BYTES, PreparedScriptApply, PreparedScriptReferenceApply, PreparedScriptStorageApply,
    ScriptFieldRecord, ScriptFieldSchema, ScriptFieldStorage, ScriptRecordSchema, ScriptReferenceAttachment,
    ScriptReplicationCatalog, ScriptReplicationError, ScriptReplicationType, ScriptReplicationTypes, ScriptSnapshot,
    decode_script_snapshot, discover_script_replication_catalog, encode_script_snapshot, extract_script_snapshot,
    prepare_script_snapshot,
};
#[cfg(feature = "script-replication")]
pub use script_commands::NetworkScriptCommands;
#[cfg(feature = "script-replication")]
pub use script_reference::{
    MAX_NETWORK_REFERENCE_ID, MAX_NETWORK_REFERENCES_PER_ENTITY, MAX_SCRIPT_REFERENCE_GRAPH_NODES,
    MAX_SCRIPT_REFERENCE_GRAPH_PAYLOAD_BYTES, MAX_SCRIPT_REFERENCE_ROOT_OCCURRENCES, NetworkReferenceApplyContext,
    NetworkReferenceId, NetworkReferenceMap, SCRIPT_REFERENCE_GRAPH_LIMITS, ScriptReferenceCompositionError,
    detach_script_reference_fields, resolve_script_reference_fields, resolve_script_reference_fields_in_transaction,
};
#[cfg(feature = "script-replication")]
pub(crate) mod script_state;

#[cfg(feature = "script-replication")]
pub(crate) mod script_interpolation;
