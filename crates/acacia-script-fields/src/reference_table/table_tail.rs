use std::collections::BTreeSet;

use acacia_core::Entity;
use thiserror::Error;

use crate::field_map::SerializedTypeOwnerKind;

use super::GCHandle;
use super::mutation::{AdoptedReference, DetachedReferenceNode, ReferenceEntry};
use super::table_types::{ReferenceTableTransaction, ScriptReferenceTable};
use super::types::{
    DETACHED_REFERENCE_EXTERNAL_FLAG, ReferenceEdgeSlot, ReferenceId, ReferenceLayoutId, ReferenceOwnerId,
    ReferencePayload,
};

pub(super) fn remap_detached_reference_id(
    raw: u64,
    local_ids: &[ReferenceId],
    external_owner: Option<ReferenceOwnerId>,
    destination_owner: ReferenceOwnerId,
    preexisting: &BTreeSet<ReferenceId>,
) -> Result<ReferenceId, ReferenceTableError> {
    if raw == 0 {
        return Ok(ReferenceId::NULL);
    }
    if raw & DETACHED_REFERENCE_EXTERNAL_FLAG != 0 {
        let external_id = ReferenceId::new(raw & !DETACHED_REFERENCE_EXTERNAL_FLAG)?;
        if external_id.is_null() {
            return Err(ReferenceTableError::NullExternalReferenceId);
        }
        let owner = external_owner.ok_or(ReferenceTableError::MissingExternalReferenceOwner)?;
        if owner != destination_owner {
            return Err(ReferenceTableError::CrossOwner {
                expected: destination_owner,
                actual: owner,
            });
        }
        if !preexisting.contains(&external_id) {
            return Err(ReferenceTableError::MissingExternalReference(external_id));
        }
        return Ok(external_id);
    }

    let index = usize::try_from(raw - 1)
        .ok()
        .filter(|index| *index < local_ids.len())
        .ok_or(ReferenceTableError::DetachedReferenceOutOfRange {
            local_id: raw,
            node_count: local_ids.len(),
        })?;
    Ok(local_ids[index])
}

impl Clone for ScriptReferenceTable {
    fn clone(&self) -> Self {
        self.clone_detached()
    }
}

fn tables_equal_ignoring_handles(left: &ScriptReferenceTable, right: &ScriptReferenceTable) -> bool {
    left.owner == right.owner
        && left.entity == right.entity
        && left.next_id == right.next_id
        && left.entries.len() == right.entries.len()
        && left.entries.iter().all(|(id, left_entry)| {
            right.entries.get(id).is_some_and(|right_entry| {
                left_entry.concrete_type_id == right_entry.concrete_type_id
                    && left_entry.layout_id == right_entry.layout_id
                    && left_entry.payload == right_entry.payload
                    && left_entry.links == right_entry.links
                    && left_entry.owner_revision == right_entry.owner_revision
                    && left_entry.fixed_revision == right_entry.fixed_revision
                    && left_entry.dynamic_revisions == right_entry.dynamic_revisions
                    && left_entry.dynamic_reference_indexes == right_entry.dynamic_reference_indexes
            })
        })
}

impl ReferenceTableTransaction<'_> {
    pub fn get(&self, id: ReferenceId) -> Option<&ReferenceEntry> {
        self.working.get(id)
    }

    pub fn create(&mut self, concrete_type_id: u64) -> Result<ReferenceId, ReferenceTableError> {
        self.working.create_staged(concrete_type_id)
    }

    pub fn insert(
        &mut self,
        concrete_type_id: u64,
        payload: ReferencePayload,
    ) -> Result<ReferenceId, ReferenceTableError> {
        self.working.insert_staged(concrete_type_id, payload)
    }

    pub fn adopt_graph(
        &mut self,
        nodes: &[DetachedReferenceNode],
        external_owner: Option<ReferenceOwnerId>,
    ) -> Result<Vec<AdoptedReference>, ReferenceTableError> {
        self.working.adopt_graph_staged(nodes, external_owner)
    }

    pub fn insert_loaded(
        &mut self,
        id: ReferenceId,
        concrete_type_id: u64,
        payload: ReferencePayload,
    ) -> Result<(), ReferenceTableError> {
        self.working.insert_loaded_staged(id, concrete_type_id, payload)
    }

    pub fn replace_payload(&mut self, id: ReferenceId, payload: ReferencePayload) -> Result<(), ReferenceTableError> {
        self.working.replace_payload_staged(id, payload)
    }

    pub fn replace_fixed(&mut self, id: ReferenceId, fixed: Vec<u8>) -> Result<(), ReferenceTableError> {
        let current = self.working.get(id).ok_or(ReferenceTableError::MissingReference(id))?;
        let payload = ReferencePayload::new(fixed, current.payload.dynamic.clone());
        self.working.replace_payload_staged(id, payload)
    }

    pub fn replace_dynamic_field(
        &mut self,
        id: ReferenceId,
        field_name: &str,
        bytes: Vec<u8>,
    ) -> Result<(), ReferenceTableError> {
        let current = self.working.get(id).ok_or(ReferenceTableError::MissingReference(id))?;
        if self.working.schema.dynamic_field_contains_reference(
            SerializedTypeOwnerKind::Reference,
            current.concrete_type_id,
            field_name,
        )? {
            return Err(ReferenceTableError::ReferenceMutationRequired {
                field_name: field_name.to_owned(),
            });
        }
        let mut dynamic = current.payload.dynamic.clone();
        dynamic.insert(field_name.to_owned(), bytes);
        let payload = ReferencePayload::new(current.payload.fixed.clone(), dynamic);
        self.working.replace_payload_staged(id, payload)
    }

    pub fn remove(&mut self, id: ReferenceId) -> Result<ReferenceEntry, ReferenceTableError> {
        self.working.remove_staged(id)
    }

    pub fn try_install_gc_handle(
        &mut self,
        id: ReferenceId,
        gc_handle: GCHandle,
    ) -> Result<GCHandle, ReferenceTableError> {
        if gc_handle == GCHandle(0) {
            return Err(ReferenceTableError::NullGCHandle);
        }
        let current = self
            .working
            .entries
            .get(&id)
            .ok_or(ReferenceTableError::MissingReference(id))?
            .gc_handle;
        if current != GCHandle(0) {
            return Ok(current);
        }
        let graph_revision = self.working.next_graph_revision()?;
        let entry = self
            .working
            .entries
            .get_mut(&id)
            .ok_or(ReferenceTableError::MissingReference(id))?;
        entry.gc_handle = gc_handle;
        self.working.graph_revision = graph_revision;
        Ok(entry.gc_handle)
    }

    pub fn take_gc_handle(&mut self, id: ReferenceId) -> Result<GCHandle, ReferenceTableError> {
        let current = self
            .working
            .entries
            .get(&id)
            .ok_or(ReferenceTableError::MissingReference(id))?
            .gc_handle;
        if current == GCHandle(0) {
            return Ok(current);
        }
        let graph_revision = self.working.next_graph_revision()?;
        let entry = self
            .working
            .entries
            .get_mut(&id)
            .ok_or(ReferenceTableError::MissingReference(id))?;
        let taken = std::mem::replace(&mut entry.gc_handle, GCHandle(0));
        self.working.graph_revision = graph_revision;
        Ok(taken)
    }

    pub fn commit(mut self) -> Result<(), ReferenceTableError> {
        self.working.validate_graph()?;
        if self.target.next_id == self.working.next_id && self.target.entries == self.working.entries {
            return Ok(());
        }
        if tables_equal_ignoring_handles(self.target, &self.working) {
            self.working.revision = self.target.revision;
            if self.working.graph_revision <= self.target.graph_revision {
                self.working.graph_revision = self.target.next_graph_revision()?;
            }
        } else {
            let minimum_revision = self.target.next_revision()?;
            if self.working.revision < minimum_revision {
                self.working.revision = minimum_revision;
            }
        }
        *self.target = self.working;
        Ok(())
    }
}

#[derive(Clone, Debug, Error, Eq, PartialEq)]
pub enum ReferenceTableError {
    #[error("reference ID zero is reserved for null")]
    NullReferenceId,
    #[error("reference table owner ID zero is reserved")]
    NullReferenceOwnerId,
    #[error("reference ID {0} exceeds the signed 64-bit wire range")]
    ReferenceIdOutOfRange(u64),
    #[error("the entity-local reference ID space is exhausted")]
    ReferenceIdExhausted,
    #[error("reference ID {0:?} already exists")]
    DuplicateReference(ReferenceId),
    #[error("reference ID {0:?} does not exist")]
    MissingReference(ReferenceId),
    #[error("reference edge {slot:?} from {source_id:?} targets missing reference ID {target:?}")]
    MissingReferenceTarget {
        source_id: Option<ReferenceId>,
        slot: Box<ReferenceEdgeSlot>,
        target: ReferenceId,
    },
    #[error(
        "reference edge {slot:?} from {source_id:?} targets {target:?} of type {actual_type:?}, which is outside contract {declared_type:?}"
    )]
    ContractMismatch {
        source_id: Option<ReferenceId>,
        slot: Box<ReferenceEdgeSlot>,
        target: ReferenceId,
        declared_type: Box<str>,
        actual_type: Box<str>,
    },
    #[error("reference belongs to owner {actual:?}, not table owner {expected:?}")]
    CrossOwner {
        expected: ReferenceOwnerId,
        actual: ReferenceOwnerId,
    },
    #[error("reference mark revision {actual_revision} is stale; table revision is {expected_revision}")]
    StaleMark {
        expected_revision: u64,
        actual_revision: u64,
    },
    #[error("staged reference commit expected revision {expected_revision}, but live table is {actual_revision}")]
    StaleStagedCommit {
        expected_revision: u64,
        actual_revision: u64,
    },
    #[error("reference table is bound to {current:?}, not requested entity {requested:?}")]
    EntityAlreadyBound { current: Entity, requested: Entity },
    #[error("GC handle zero is reserved for an unattached managed shell")]
    NullGCHandle,
    #[error("reference table mutation revision is exhausted")]
    RevisionExhausted,
    #[error("invalid reference schema: {0}")]
    InvalidSchema(String),
    #[error("unknown concrete type ID {0:#018x}")]
    UnknownConcreteType(u64),
    #[error(
        "reference type {full_name:?} ({concrete_type_id:#018x}) has the layout {next:?}, \
         but a stored row of it has {previous:?}"
    )]
    ReferenceLayoutChanged {
        concrete_type_id: u64,
        full_name: String,
        previous: ReferenceLayoutId,
        next: ReferenceLayoutId,
    },
    #[error("reference type {full_name:?} ({concrete_type_id:#018x}) is not factory eligible")]
    ReferenceTypeNotFactoryEligible { concrete_type_id: u64, full_name: String },
    #[error("unknown {owner_kind:?} serialized type {owner_type_id:#018x}")]
    UnknownSerializedType {
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
    },
    #[error("{owner_kind:?} type {owner_type_id:#018x} fixed payload has {actual} bytes; expected {expected}")]
    FixedPayloadSize {
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        expected: usize,
        actual: usize,
    },
    #[error("{owner_kind:?} type {owner_type_id:#018x} payload contains unexpected dynamic field {field_name:?}")]
    UnexpectedDynamicField {
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: String,
    },
    #[error("{owner_kind:?} type {owner_type_id:#018x} payload is missing dynamic field {field_name:?}")]
    MissingDynamicField {
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: String,
    },
    #[error("{owner_kind:?} type {owner_type_id:#018x} dynamic field {field_name:?} has invalid bytes")]
    InvalidDynamicPayload {
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: String,
    },
    #[error("malformed serialized-reference payload")]
    MalformedReferencePayload,
    #[error("a detached reference graph must contain at least one node")]
    EmptyDetachedGraph,
    #[error("detached reference graph contains {0} nodes, exceeding the RID wire range")]
    DetachedGraphTooLarge(usize),
    #[error("detached reference local ID {local_id} is outside graph node range 1..={node_count}")]
    DetachedReferenceOutOfRange { local_id: u64, node_count: usize },
    #[error("detached graph external RID encoding requires the destination table owner")]
    MissingExternalReferenceOwner,
    #[error("detached graph external RID encoding contains reserved reference ID zero")]
    NullExternalReferenceId,
    #[error("detached graph targets missing pre-attached reference ID {0:?}")]
    MissingExternalReference(ReferenceId),
    #[error("adoption rollback reference identity changed for {reference_id:?}")]
    AdoptionIdentityChanged { reference_id: ReferenceId },
    #[error("an owner-payload mutation requires at least one field patch")]
    EmptyMutationPatches,
    #[error("owner-payload mutation repeats field {0:?}")]
    DuplicateMutationField(String),
    #[error("owner-payload mutation patches are not in .NET ordinal order: {previous:?} precedes {next:?}")]
    MutationPatchesOutOfOrder { previous: String, next: String },
    #[error("unknown mutation field {field_name:?} on {owner_kind:?} type {owner_type_id:#018x}")]
    UnknownMutationField {
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: String,
    },
    #[error(
        "mutation field {field_name:?} requires {expected} bytes; previous has {previous} and replacement has {replacement}"
    )]
    MutationPatchSize {
        field_name: String,
        expected: usize,
        previous: usize,
        replacement: usize,
    },
    #[error("mutation field {field_name:?} no longer has the expected previous bytes")]
    MutationPatchStale { field_name: String },
    #[error("mutation field {field_name:?} no longer has the committed replacement bytes")]
    MutationPatchChanged { field_name: String },
    #[error("invalid owner-payload mutation source: {0}")]
    InvalidMutationSource(String),
    #[error(
        "reference mutation source {source_id:?} has type {actual_type_id:#018x}, expected {expected_type_id:#018x}"
    )]
    MutationSourceTypeMismatch {
        source_id: ReferenceId,
        expected_type_id: u64,
        actual_type_id: u64,
    },
    #[error("reference mutation source {source_id:?} has layout {actual_layout:?}, expected {expected_layout:?}")]
    MutationSourceLayoutMismatch {
        source_id: ReferenceId,
        expected_layout: ReferenceLayoutId,
        actual_layout: ReferenceLayoutId,
    },
    #[error("mutation rollback source identity does not match its token")]
    MutationRollbackSourceMismatch,
    #[error("mutation rollback revision {actual_revision} is stale; table revision is {expected_revision}")]
    StaleMutationRollback {
        expected_revision: u64,
        actual_revision: u64,
    },
    #[error("mutation owner payload changed after commit")]
    MutationPayloadChanged,
    #[error("mutation rollback patches do not restore the exact prior owner payload")]
    MutationRollbackPatchMismatch,
    #[error("serialized-reference field {field_name:?} must be written through atomic reference mutation")]
    ReferenceMutationRequired { field_name: String },
}
