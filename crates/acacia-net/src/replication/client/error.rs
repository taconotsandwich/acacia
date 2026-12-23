use std::num::{NonZeroU32, NonZeroU64};

use acacia_core::Entity;
use acacia_script_fields::reference_table::table_tail::ReferenceTableError;
use thiserror::Error;

use crate::core::net::ConnectionId;

use super::super::entity::{NetworkEntityError, NetworkEntityId};
use super::super::script::ScriptReplicationError;
use super::super::script_reference::ScriptReferenceCompositionError;

#[derive(Debug, Error)]
pub enum ClientApplyError {
    #[error("replicated node asset {0} is still loading")]
    NodeAssetNotReady(acacia_core::AssetId),
    #[error("replicated node asset cannot be hydrated: {0}")]
    NodeAsset(String),
    #[error("replicated node hierarchy is invalid")]
    NodeHierarchy,
    #[error("authored script fields are invalid: {0}")]
    AuthoredFields(String),
    #[error("replicated node initialization failed: {0}")]
    NodeInitialization(#[from] acacia_node::NodeInitializationError),
    #[error("native script storage failed: {0}")]
    NativeStorage(String),
    #[error("replication sequence from peer {peer:?} replayed {actual} after {previous}")]
    SequenceReplay {
        peer: ConnectionId,
        previous: NonZeroU64,
        actual: NonZeroU64,
    },
    #[error("replication sequence from peer {peer:?} has a gap: expected {expected}, got {actual}")]
    SequenceGap {
        peer: ConnectionId,
        expected: NonZeroU64,
        actual: NonZeroU64,
    },
    #[error("replication sequence space for peer {peer:?} is exhausted")]
    SequenceExhausted { peer: ConnectionId },
    #[error("replication client peer count exceeds the limit {limit}")]
    PeerLimit { limit: usize },
    #[error("replication client network-reference entity count exceeds the per-peer limit {limit}")]
    ReferenceEntityLimit { limit: usize },
    #[error("replication client network-reference mappings would use {actual}, exceeding the aggregate limit {limit}")]
    ReferenceMappingLimit { limit: usize, actual: usize },
    #[error("the installed script dispatch scope rejected the replication operation")]
    DispatchScopeRejected,
    #[error("the installed script dispatch scope did not invoke the replication operation")]
    DispatchScopeInvocation,
    #[error("replication client managed mutation requires ScriptDispatchScope")]
    MissingDispatchScope,
    #[error("replication client mutation cannot reenter active managed dispatch {serial}")]
    ManagedDispatchReentry { serial: u64 },
    #[error("replication client requires NetworkEntityMappings")]
    MissingMappings,
    #[error("replication client requires ScriptTypeMap")]
    MissingScriptTypes,
    #[error("replication client requires FieldMapResource")]
    MissingFieldMap,
    #[error("replication client requires ManagedScriptStore")]
    MissingManagedScriptStore,
    #[error("replication client has active script ownership but no compiled cleanup schema")]
    MissingCleanupSchema,
    #[error(
        "replication cleanup schema changed after ownership was recorded: registration {compiled_registration}->{active_registration}, field map {compiled_field_map}->{active_field_map}"
    )]
    CleanupSchemaChanged {
        compiled_registration: u64,
        active_registration: u64,
        compiled_field_map: u64,
        active_field_map: u64,
    },
    #[error("script registration changed after catalog discovery: catalog {catalog}, active {active}")]
    RegistrationRevisionMismatch { catalog: u64, active: u64 },
    #[error("script snapshots are not strictly sorted at index {index}")]
    NonCanonicalScriptOrder { index: usize },
    #[error("script {script_type_id:#018x} on network entity {entity:?} is both updated and removed")]
    ConflictingScriptMutation {
        entity: NetworkEntityId,
        script_type_id: u64,
    },
    #[error(
        "{entity:?} script type {script_type_id:#018x} is new or acknowledged, but its snapshot lacks field {field_id}"
    )]
    IncompleteScript {
        entity: NetworkEntityId,
        script_type_id: u64,
        field_id: NonZeroU32,
    },
    #[error("network entity {0:?} is not mapped and is not spawned by this batch")]
    UnknownNetworkEntity(NetworkEntityId),
    #[error("network entity {0:?} is already mapped and cannot be spawned again")]
    DuplicateSpawn(NetworkEntityId),
    #[error("network entity {0:?} is reserved and cannot receive state without hydration")]
    UnhydratedReservedEntity(NetworkEntityId),
    #[error("network entity {network_id:?} resolves to dead local entity {entity:?}")]
    DeadMappedEntity {
        network_id: NetworkEntityId,
        entity: Entity,
    },
    #[error("network entity {0:?} carries script state while being despawned")]
    StateForDespawn(NetworkEntityId),
    #[error("network script {script_type_id:#018x} collides with local script state on entity {entity:?}")]
    LocalScriptCollision {
        entity: NetworkEntityId,
        script_type_id: u64,
    },
    #[error("script {script_type_id:#018x} on network entity {entity:?} is not directly owned by replication")]
    UnownedScriptRemoval {
        entity: NetworkEntityId,
        script_type_id: u64,
    },
    #[error("network entity {0:?} has no replication script ownership state")]
    MissingScriptOwnership(NetworkEntityId),
    #[error("replication client owned-script count would use {actual}, exceeding the aggregate limit {limit}")]
    OwnedScriptLimit { limit: usize, actual: usize },
    #[error("network entity {entity:?} owns {actual} scripts, exceeding the per-entity limit {limit}")]
    EntityOwnedScriptLimit {
        entity: NetworkEntityId,
        limit: usize,
        actual: usize,
    },
    #[error("script {script_type_id:#018x} has conflicting non-network pending storage")]
    PendingStorageConflict { script_type_id: u64 },
    #[error("script type {script_type_id:#018x} has no committed runtime metadata")]
    MissingScriptMetadata { script_type_id: u64 },
    #[error("script type {script_type_id:#018x} has no field-map metadata")]
    MissingScriptFieldMap { script_type_id: u64 },
    #[error("script type {script_type_id:#018x} has no valid packet layout metadata")]
    MissingScriptPacketLayout { script_type_id: u64 },
    #[error("script type {script_type_id:#018x} has inconsistent fixed storage metadata")]
    FixedStorageMetadata { script_type_id: u64 },
    #[error("script type {script_type_id:#018x} is missing fixed storage on {entity:?}")]
    MissingFixedStorage {
        entity: NetworkEntityId,
        script_type_id: u64,
    },
    #[error("script type {script_type_id:#018x} dynamic field {field_name:?} has no default")]
    MissingDynamicDefault { script_type_id: u64, field_name: String },
    #[error("script {script_type_id:#018x} requires unknown script {required_type_id:#018x}")]
    UnknownRequiredScript { script_type_id: u64, required_type_id: u64 },
    #[error("required script graph contains a cycle at {script_type_id:#018x}")]
    RequiredScriptCycle { script_type_id: u64 },
    #[error("script {script_type_id:#018x} requires missing script {required_type_id:#018x} after this batch")]
    MissingRequiredScript { script_type_id: u64, required_type_id: u64 },
    #[error("script reference storage is missing for entity {0:?}")]
    MissingReferenceTable(NetworkEntityId),
    #[error("script reference retirement requires a managed dispatcher")]
    MissingRetirementDispatcher,
    #[error("script storage epoch is exhausted")]
    StorageEpochExhausted,
    #[error("replication commit invariant failed: {0}")]
    CommitInvariant(&'static str),
    #[error("required scripting storage component {0} is not registered")]
    MissingStorageComponent(&'static str),
    #[error(transparent)]
    NetworkEntity(#[from] NetworkEntityError),
    #[error(transparent)]
    Script(#[from] ScriptReplicationError),
    #[error(transparent)]
    ScriptReference(#[from] ScriptReferenceCompositionError),
    #[error(transparent)]
    ReferenceTable(#[from] ReferenceTableError),
}
