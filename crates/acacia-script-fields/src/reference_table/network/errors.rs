use thiserror::Error;

use super::super::table_tail::ReferenceTableError;
use super::super::types::ReferenceEdgeSlot;
use super::field::DETACHED_GRAPH_VERSION;
use super::field::ReferenceFieldStorage;
use crate::field_map::SerializedTypeOwnerKind;

#[derive(Clone, Debug, Error, Eq, PartialEq)]
pub enum ReferenceFieldRemapError {
    #[error(transparent)]
    ReferenceTable(#[from] ReferenceTableError),
    #[error("unknown {owner_kind:?} type {owner_type_id:#018x} field {field_name:?}")]
    UnknownField {
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: String,
    },
    #[error("{owner_kind:?} type {owner_type_id:#018x} field {field_name:?} uses {expected:?} storage, not {actual:?}")]
    StorageMismatch {
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: String,
        expected: ReferenceFieldStorage,
        actual: ReferenceFieldStorage,
    },
    #[error("{owner_kind:?} type {owner_type_id:#018x} {storage:?} field {field_name:?} has no RID slots")]
    NoReferenceSlots {
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: String,
        storage: ReferenceFieldStorage,
    },
    #[error(
        "{owner_kind:?} type {owner_type_id:#018x} fixed field {field_name:?} requires {expected} bytes, got {actual}"
    )]
    PayloadSize {
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: String,
        expected: usize,
        actual: usize,
    },
}

#[derive(Clone, Debug, Error, Eq, PartialEq)]
pub enum DetachedReferenceGraphError {
    #[error(transparent)]
    ReferenceTable(#[from] ReferenceTableError),
    #[error("{resource} uses {actual}, exceeding the limit {limit}")]
    LimitExceeded {
        resource: &'static str,
        limit: usize,
        actual: usize,
    },
    #[error("{resource} length {actual} exceeds the detached graph wire range")]
    LengthOutOfRange { resource: &'static str, actual: usize },
    #[error("detached reference graph wire length overflowed")]
    WireLengthOverflow,
    #[error("detached reference graph has invalid magic")]
    InvalidMagic,
    #[error("detached reference graph version {0} is unsupported; expected {DETACHED_GRAPH_VERSION}")]
    UnsupportedVersion(u16),
    #[error("detached reference graph flags {0:#06x} are unsupported")]
    UnsupportedFlags(u16),
    #[error("detached reference graph ended before its declared payload")]
    UnexpectedEndOfWire,
    #[error("malformed detached reference graph: {0}")]
    MalformedWire(&'static str),
    #[error("detached reference graph contains {0} trailing bytes")]
    TrailingBytes(usize),
    #[error("detached reference dynamic field name is not valid UTF-8")]
    InvalidFieldNameUtf8,
    #[error("detached reference dynamic fields are not in canonical order: {previous:?} precedes {next:?}")]
    NonCanonicalFieldOrder { previous: String, next: String },
    #[error("detached reference root {root_index} targets local ID {local_id}, outside graph range 1..={node_count}")]
    RootOutOfRange {
        root_index: usize,
        local_id: u32,
        node_count: usize,
    },
    #[error(
        "detached reference node {source_local_id} edge {slot:?} targets local ID {local_id}, outside graph range 1..={node_count}"
    )]
    NodeReferenceOutOfRange {
        source_local_id: usize,
        slot: Box<ReferenceEdgeSlot>,
        local_id: u64,
        node_count: usize,
    },
    #[error("detached reference node order is not canonical: expected local ID {expected}, encountered {actual}")]
    NonCanonicalNodeOrder { expected: usize, actual: usize },
    #[error("detached reference node {local_id} is unreachable from the selected roots")]
    UnreachableNode { local_id: usize },
    #[error(
        "detached reference node {local_id} type {concrete_type_id:#018x} has layout {actual:#018x}, expected {expected:#018x}"
    )]
    LayoutMismatch {
        local_id: usize,
        concrete_type_id: u64,
        expected: u64,
        actual: u64,
    },
    #[error(
        "detached reference node {source_local_id} edge {slot:?} targets node {target_local_id} of type {actual_type:?}, outside contract {declared_type:?}"
    )]
    ContractMismatch {
        source_local_id: usize,
        slot: Box<ReferenceEdgeSlot>,
        target_local_id: usize,
        declared_type: Box<str>,
        actual_type: Box<str>,
    },
}
