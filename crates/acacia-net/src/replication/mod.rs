//! Replication of script state over the network.
//!
//! [`ReplicationPlugin`] is the way in: the server sends the replicated
//! fields of Rust and C# scripts, clients apply them, and both run over a
//! `NetPlugin` session.
//!
//! - `runtime`: the plugin, its system sets and the per-frame work of both
//!   roles.
//! - `server`: when each field last changed, and the snapshots that bring each
//!   client up to date.
//! - `client`: snapshots prepared, checked and applied as one step.
//! - `wire`: the messages between them and their limits.
//! - `schema`, `script`, `script_reference`: the script types both sides
//!   agree on, their field values and the references in them.
//! - `entity`: network identities, and which local entity stands for each.
//! - `bridge`, `native_transport`: the bounded queues between replication and
//!   a transport, and the native transport on the other end.

pub mod bridge;
pub mod client;
pub mod entity;
pub mod identity;
pub mod input_progress;
mod lookup;
pub(crate) mod native_transport;
pub mod network_clock;
pub mod ownership;
pub mod runtime;
pub mod schema;
pub mod script;
mod script_commands;
pub(crate) mod script_interpolation;
pub mod script_reference;
pub(crate) mod script_state;
pub mod server;
pub mod wire;

pub use bridge::{
    MAX_REPLICATION_BRIDGE_BATCHES, MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER, MAX_REPLICATION_BRIDGE_BYTES,
    MAX_REPLICATION_BRIDGE_BYTES_PER_PEER, MAX_REPLICATION_BRIDGE_DISCONNECT_REQUESTS, MAX_REPLICATION_BRIDGE_PEERS,
    ReplicationBridgeBatch, ReplicationBridgeDisconnectLease, ReplicationBridgeError, ReplicationBridgeLease,
    ReplicationBridgeSession, ReplicationBridgeStatus,
};
pub use client::{ClientApplyError, ClientReplication};
pub use entity::{
    InboundEntityLeaseState, MAX_ACTIVE_NETWORK_ENTITIES, MAX_NETWORK_ENTITY_MAPPINGS,
    MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER, MAX_NETWORK_ENTITY_PEERS, NetworkEntityAllocator, NetworkEntityError,
    NetworkEntityId, NetworkEntityMappings, NetworkEntityRegistry,
};
pub use identity::{
    NetworkIdentity, NetworkIdentityError, NetworkScriptExt, disconnect_network_peer, network_identity,
    set_network_owner,
};
pub use input_progress::{NetworkInputAck, ScriptInputProgress, network_input_ack};
pub use lookup::network_entity;
pub use network_clock::{NetworkClock, NetworkTime, network_time};
pub use ownership::NetworkEntityOwner;
pub use runtime::{
    MAX_REPLICATION_ERROR_BYTES, REPLICATION_APPLY_SET, REPLICATION_EMIT_SET, ReplicationPlugin, ReplicationStatus,
};
pub use schema::{
    MAX_SCHEMA_HANDSHAKE_PEERS, MAX_SCRIPT_SCHEMA_ROWS, PeerSchemaReadiness, SchemaGeneration, SchemaHandshakeError,
    ScriptReplicationSchema, ScriptSchemaAccept, ScriptSchemaDigest, ScriptSchemaHandshake, ScriptSchemaOffer,
    ScriptSchemaRow, ScriptSchemaRows,
};
pub use script::{
    DetachedScriptReferences, MAX_SCRIPT_FIELDS_PER_SNAPSHOT, MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES,
    MAX_SCRIPT_SNAPSHOT_BYTES, PreparedScriptApply, PreparedScriptReferenceApply, PreparedScriptStorageApply,
    ScriptFieldRecord, ScriptFieldSchema, ScriptFieldStorage, ScriptRecordSchema, ScriptReferenceAttachment,
    ScriptReplicationCatalog, ScriptReplicationError, ScriptReplicationType, ScriptReplicationTypes, ScriptSnapshot,
    decode_script_snapshot, discover_script_replication_catalog, encode_script_snapshot, extract_script_snapshot,
    prepare_script_snapshot,
};
pub use script_commands::NetworkScriptCommands;
pub use script_reference::{
    MAX_NETWORK_REFERENCE_ID, MAX_NETWORK_REFERENCES_PER_ENTITY, MAX_SCRIPT_REFERENCE_GRAPH_NODES,
    MAX_SCRIPT_REFERENCE_GRAPH_PAYLOAD_BYTES, MAX_SCRIPT_REFERENCE_ROOT_OCCURRENCES, NetworkReferenceApplyContext,
    NetworkReferenceId, NetworkReferenceMap, SCRIPT_REFERENCE_GRAPH_LIMITS, ScriptReferenceCompositionError,
    detach_script_reference_fields, resolve_script_reference_fields, resolve_script_reference_fields_in_transaction,
};
pub use server::{
    MAX_REPLICATION_SERVER_SCRIPTS, ServerEmission, ServerPeerFailure, ServerReplication, ServerReplicationError,
};
pub use wire::{
    MAX_SCRIPT_SNAPSHOTS_PER_BATCH, MAX_STRUCTURAL_ENTITIES_PER_MESSAGE, NetworkScriptKey, ReplicationAck,
    ReplicationMessage, ReplicationWireError, SnapshotBatch, SnapshotTime, decode_replication_message,
    encode_replication_message,
};
