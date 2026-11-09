use std::num::{NonZeroU32, NonZeroU64};

use thiserror::Error;

use super::super::schema::SchemaHandshakeError;
use super::catalog::ScriptFieldStorage;
use super::snapshot::SCRIPT_SNAPSHOT_V1;
use super::{
    MAX_SCRIPT_FIELDS_PER_SNAPSHOT, MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES,
    MAX_SCRIPT_SNAPSHOT_BYTES,
};

pub(super) fn nonzero_u64(
    value: u64,
    field: &'static str,
) -> Result<NonZeroU64, ScriptReplicationError> {
    NonZeroU64::new(value).ok_or(ScriptReplicationError::ZeroIdentity { field })
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ScriptReplicationError {
    #[error("{field} must be nonzero")]
    ZeroIdentity { field: &'static str },
    #[error("runtime script type {script_type_id:#018x} appears more than once")]
    DuplicateRuntimeScript { script_type_id: u64 },
    #[error("field-map script type {script_type_id:#018x} appears more than once")]
    DuplicateMetadataScript { script_type_id: u64 },
    #[error("field-map script type {script_type_id:#018x} has no committed runtime registration")]
    MissingRuntimeScript { script_type_id: u64 },
    #[error("runtime script type {script_type_id:#018x} has no field-map metadata")]
    MissingMetadataScript { script_type_id: u64 },
    #[error("field-map/runtime registration set mismatch: metadata {metadata}, runtime {runtime}")]
    RegistrationSetMismatch { metadata: usize, runtime: usize },
    #[error(
        "script type {script_type_id:#018x} layout mismatch: metadata {metadata:#018x}, runtime {runtime:#018x}"
    )]
    LayoutMismatch {
        script_type_id: u64,
        metadata: u64,
        runtime: u64,
    },
    #[error("invalid script metadata: {0}")]
    InvalidMetadata(String),
    #[error(transparent)]
    SchemaHandshake(#[from] SchemaHandshakeError),
    #[error("script snapshot field count {actual} exceeds {MAX_SCRIPT_FIELDS_PER_SNAPSHOT}")]
    FieldCountLimit { actual: usize },
    #[error("script field {field_id} byte count {actual} exceeds {maximum}")]
    FieldBytesLimit {
        field_id: NonZeroU32,
        actual: usize,
        maximum: usize,
    },
    #[error("script snapshot byte count {actual} exceeds {MAX_SCRIPT_SNAPSHOT_BYTES}")]
    SnapshotBytesLimit { actual: usize },
    #[error("script reference attachment is empty")]
    EmptyReferenceAttachment,
    #[error(
        "script reference attachment byte count {actual} exceeds {MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES}"
    )]
    ReferenceAttachmentLimit { actual: usize },
    #[error("script field {field_id} appears more than once")]
    DuplicateField { field_id: NonZeroU32 },
    #[error("script fields are not sorted: {previous} precedes {current}")]
    NonCanonicalFieldOrder {
        previous: NonZeroU32,
        current: NonZeroU32,
    },
    #[error("script snapshots are not in canonical order at index {index}")]
    NonCanonicalSnapshotOrder { index: usize },
    #[error("invalid script snapshot magic")]
    InvalidSnapshotMagic,
    #[error("script snapshot: unsupported version {version}; expected {SCRIPT_SNAPSHOT_V1}")]
    UnsupportedSnapshotVersion { version: u16 },
    #[error("script snapshot flags contain reserved bits: {flags:#06x}")]
    ReservedSnapshotFlags { flags: u16 },
    #[error("script field storage tag {value} is invalid")]
    InvalidFieldStorage { value: u8 },
    #[error("script field replication policy bits are invalid: {bits:#04x}")]
    InvalidReplicationPolicy { bits: u8 },
    #[error("script field reserved bits are nonzero: {bits:#06x}")]
    ReservedFieldBits { bits: u16 },
    #[error("script reference attachment flag and byte count disagree")]
    ReferenceAttachmentFlagMismatch,
    #[error("script snapshot is truncated at byte {offset}; needs {needed} more bytes")]
    TruncatedSnapshot { offset: usize, needed: usize },
    #[error("script snapshot has {count} trailing bytes")]
    TrailingSnapshotBytes { count: usize },
    #[error("script type {script_type_id:#018x} has no replicated schema")]
    UnknownScriptSchema { script_type_id: u64 },
    #[error(
        "script type {script_type_id:#018x} schema mismatch: layout expected {expected_layout:#018x}, got {actual_layout:#018x}; network expected {expected_network_schema:#018x}, got {actual_network_schema:#018x}"
    )]
    SchemaIdentityMismatch {
        script_type_id: u64,
        expected_layout: u64,
        actual_layout: u64,
        expected_network_schema: u64,
        actual_network_schema: u64,
    },
    #[error("script snapshot contains unknown field {field_id}")]
    UnexpectedField { field_id: NonZeroU32 },
    #[error("script snapshot is missing replicated field {field_id}")]
    MissingField { field_id: NonZeroU32 },
    #[error("script field {field_id} storage mismatch: expected {expected:?}, got {actual:?}")]
    FieldStorageMismatch {
        field_id: NonZeroU32,
        expected: ScriptFieldStorage,
        actual: ScriptFieldStorage,
    },
    #[error(
        "script field {field_id} replication policy mismatch: expected {expected:?}, got {actual:?}"
    )]
    FieldPolicyMismatch {
        field_id: NonZeroU32,
        expected: acacia_scripting_core::ReplicationPolicy,
        actual: acacia_scripting_core::ReplicationPolicy,
    },
    #[error("script fixed field {field_id} size mismatch: expected {expected}, got {actual}")]
    FixedFieldSizeMismatch {
        field_id: NonZeroU32,
        expected: usize,
        actual: usize,
    },
    #[error("script dynamic field {field_id} has malformed canonical binary bytes")]
    MalformedDynamicField { field_id: NonZeroU32 },
    #[error("script fixed blob is missing")]
    MissingFixedBlob,
    #[error("script fixed blob size mismatch: expected {expected}, got {actual}")]
    FixedBlobSizeMismatch { expected: usize, actual: usize },
    #[error("script dynamic-field storage is missing")]
    MissingDynamicStorage,
    #[error("script dynamic field {name} ({field_id}) is missing")]
    MissingDynamicField { field_id: NonZeroU32, name: String },
    #[error("detached reference field {field_id} is missing")]
    MissingDetachedReferenceField { field_id: NonZeroU32 },
    #[error("detached reference field {field_id} is not selected by the schema")]
    UnexpectedDetachedReferenceField { field_id: NonZeroU32 },
    #[error("script reference fields require one detached reference attachment")]
    MissingReferenceAttachment,
    #[error("a script reference attachment has no selected reference fields")]
    ReferenceAttachmentWithoutFields,
    #[error("detached reference graph semantic validation is required before commit")]
    ReferenceIntegrationRequired,
    #[error("script registration revision mismatch: expected {expected}, got {actual}")]
    RegistrationRevisionMismatch { expected: u64, actual: u64 },
    #[error("the prepared script snapshot has no detached reference integration pending")]
    NoReferenceIntegrationPending,
    #[error("resolved reference field count mismatch: expected {expected}, got {actual}")]
    ResolvedReferenceFieldCountMismatch { expected: usize, actual: usize },
    #[error("resolved reference field set mismatch: expected field {expected_id}, got {actual_id}")]
    ResolvedReferenceFieldMismatch {
        expected_id: NonZeroU32,
        actual_id: NonZeroU32,
    },
    #[error("resolved field {field_id} is not a reference-bearing schema field")]
    ResolvedNonReferenceField { field_id: NonZeroU32 },
}
