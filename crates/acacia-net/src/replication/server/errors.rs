use std::num::NonZeroU64;

use acacia_core::Entity;
use thiserror::Error;

use crate::core::net::ConnectionId;

use super::super::bridge::{MAX_REPLICATION_BRIDGE_PEERS, ReplicationBridgeError};
use super::super::entity::{NetworkEntityError, NetworkEntityId};
use super::super::script::ScriptReplicationError;
use super::super::script_reference::ScriptReferenceCompositionError;
use super::super::wire::ReplicationWireError;
use super::MAX_REPLICATION_SERVER_SCRIPTS;
use crate::core::net::SessionRole;

#[derive(Debug, Error, Eq, PartialEq)]
pub enum ServerReplicationError {
    #[error("authored node instance root {root:?} has inconsistent source identity")]
    InvalidNodeInstance { root: Entity },
    #[error("replicated node {entity:?} has no initial pose")]
    MissingNodePose { entity: Entity },
    #[error("replicated node hierarchy contains an unavailable parent or cycle")]
    InvalidNodeHierarchy,

    #[error("replication server requires a server or host bridge role, got {role:?}")]
    InvalidBridgeRole { role: SessionRole },
    #[error("replication server bridge generation must be nonzero")]
    ZeroBridgeGeneration,
    #[error("network entity registry instance space is exhausted")]
    RegistryInstanceSpaceExhausted,
    #[error(
        "network entity registry changed from instance {previous} to {current} while replication peers were active"
    )]
    RegistryInstanceChanged { previous: u64, current: u64 },
    #[error("replication ready peer count {actual} exceeds {MAX_REPLICATION_BRIDGE_PEERS}")]
    ReadyPeerLimit { actual: usize },
    #[error("replication ready peer list contains duplicate {peer:?}")]
    DuplicateReadyPeer { peer: ConnectionId },
    #[error("replication server does not know peer {peer:?}")]
    UnknownPeer { peer: ConnectionId },
    #[error("replication peer {peer:?} acknowledged before a retained snapshot")]
    AckBeforeSnapshot { peer: ConnectionId },
    #[error("replication peer {peer:?} acknowledged {received}, beyond retained sequence {retained}")]
    AckBeyondRetained {
        peer: ConnectionId,
        retained: NonZeroU64,
        received: NonZeroU64,
    },
    #[error("replication server sequence space is exhausted")]
    SequenceExhausted,
    #[error("replication server membership revision space is exhausted")]
    MembershipRevisionExhausted,
    #[error("replication server counter overflow")]
    CounterOverflow,
    #[error("replication server is missing world resource {0}")]
    MissingResource(&'static str),
    #[error("script catalog revision {catalog} differs from runtime revision {runtime}")]
    CatalogRevisionMismatch { catalog: u64, runtime: u64 },
    #[error("runtime script type {script_type_id:#018x} is missing")]
    MissingRuntimeScript { script_type_id: u64 },
    #[error("catalog script type {script_type_id:#018x} is missing")]
    MissingCatalogScript { script_type_id: u64 },
    #[error("script type {script_type_id:#018x} runtime blob size mismatch: expected {expected}, got {actual}")]
    RuntimeBlobSizeMismatch {
        script_type_id: u64,
        expected: usize,
        actual: usize,
    },
    #[error("current replicated script count {actual} exceeds {MAX_REPLICATION_SERVER_SCRIPTS}")]
    CurrentScriptLimit { actual: usize },
    #[error("peer entity baseline capacity exceeded")]
    PeerEntityBaselineLimit,
    #[error("peer script baseline capacity exceeded")]
    PeerScriptBaselineLimit,
    #[error("peer {peer:?} raises aggregate entity baseline count to {projected}, exceeding {limit}")]
    AggregatePeerEntityBaselineLimit {
        peer: ConnectionId,
        projected: usize,
        limit: usize,
    },
    #[error("peer {peer:?} raises aggregate script baseline count to {projected}, exceeding {limit}")]
    AggregatePeerScriptBaselineLimit {
        peer: ConnectionId,
        projected: usize,
        limit: usize,
    },
    #[error(
        "network entity {entity:?} script type {script_type_id:#018x} is missing required replicated script type {required_type_id:#018x}"
    )]
    MissingRequiredScript {
        entity: NetworkEntityId,
        script_type_id: u64,
        required_type_id: u64,
    },
    #[error(
        "entity {entity:?} script type {script_type_id:#018x} is missing live required script storage for type {required_type_id:#018x}"
    )]
    MissingLiveRequiredScript {
        entity: Entity,
        script_type_id: u64,
        required_type_id: u64,
    },
    #[error("replicated script dependency graph contains a cycle")]
    ScriptDependencyCycle,
    #[error("network entity {entity:?} reference identity count exceeds {limit}")]
    ReferenceIdentityCapacity { entity: NetworkEntityId, limit: usize },
    #[error("aggregate server reference identity count exceeds {limit}")]
    AggregateReferenceIdentityLimit { limit: usize },
    #[error("network entity {entity:?} reference identity space is exhausted")]
    ReferenceIdentityExhausted { entity: NetworkEntityId },
    #[error("entity {entity:?} has no stable network identity")]
    MissingNetworkIdentity { entity: Entity },
    #[error("entity {entity:?} attaches script type {script_type_id:#018x} more than once")]
    DuplicateAttachedScript { entity: Entity, script_type_id: u64 },
    #[error("mutation owner uses invalid local entity bits {entity_bits:#018x}")]
    InvalidMutationEntity { entity_bits: u64 },
    #[error("script mutation field ID must be nonzero")]
    ZeroMutationFieldId,
    #[error(
        "script mutation type {script_type_id:#018x} layout mismatch: expected {expected:#018x}, got {actual:#018x}"
    )]
    MutationLayoutMismatch {
        script_type_id: u64,
        expected: u64,
        actual: u64,
    },
    #[error("one replication change cannot fit a bounded transport chunk")]
    ChangeExceedsChunkLimit,
    #[error("entity {entity:?} has no managed script entry for type {script_type_id:#018x}")]
    MissingManagedScript { entity: Entity, script_type_id: u64 },
    #[error("native script storage failed: {0}")]
    NativeStorage(String),
    #[error("script type {script_type_id:#018x} has no fixed-field storage")]
    MissingFixedStorage { script_type_id: u64 },
    #[error("script type {script_type_id:#018x} has no dynamic storage")]
    MissingDynamicStorage { script_type_id: u64 },
    #[error("script type {script_type_id:#018x} is missing dynamic field {field_name}")]
    MissingDynamicField { script_type_id: u64, field_name: String },
    #[error("script type {script_type_id:#018x} dynamic field {field_name} is not canonical binary")]
    NonCanonicalDynamicEncoding { script_type_id: u64, field_name: String },
    #[error("replication peer {peer:?} bridge enqueue failed: {source}")]
    PeerBridge {
        peer: ConnectionId,
        source: ReplicationBridgeError,
    },
    #[error(transparent)]
    Entity(#[from] NetworkEntityError),
    #[error(transparent)]
    Script(#[from] ScriptReplicationError),
    #[error(transparent)]
    Reference(#[from] ScriptReferenceCompositionError),
    #[error(transparent)]
    Wire(#[from] ReplicationWireError),
}
