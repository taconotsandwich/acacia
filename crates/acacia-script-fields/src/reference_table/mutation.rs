use std::collections::BTreeMap;

use crate::field_map::SerializedTypeOwnerKind;

use super::GCHandle;
use super::table_tail::ReferenceTableError;
use super::types::ReferenceEdgeSlot;
use super::types::ReferenceEdgeStorage;
use super::types::ReferenceId;
use super::types::ReferenceLayoutId;
use super::types::ReferenceLink;
use super::types::ReferenceOwnerId;
use super::types::ReferencePayload;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DetachedReferenceNode {
    pub(super) concrete_type_id: u64,
    pub(super) payload: ReferencePayload,
}

impl DetachedReferenceNode {
    pub fn new(concrete_type_id: u64, payload: ReferencePayload) -> Self {
        Self {
            concrete_type_id,
            payload,
        }
    }

    pub const fn concrete_type_id(&self) -> u64 {
        self.concrete_type_id
    }

    pub fn payload(&self) -> &ReferencePayload {
        &self.payload
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdoptedReference {
    pub(super) local_id: u64,
    pub(super) id: ReferenceId,
    pub(super) concrete_type_id: u64,
    pub(super) layout_id: ReferenceLayoutId,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReferenceMutationPatch {
    pub(super) field_name: String,
    pub(super) expected: Vec<u8>,
    pub(super) replacement: Vec<u8>,
}

impl ReferenceMutationPatch {
    pub fn new(field_name: String, expected: Vec<u8>, replacement: Vec<u8>) -> Self {
        Self {
            field_name,
            expected,
            replacement,
        }
    }

    pub fn field_name(&self) -> &str {
        &self.field_name
    }

    pub fn expected(&self) -> &[u8] {
        &self.expected
    }

    pub fn replacement(&self) -> &[u8] {
        &self.replacement
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReferenceMutationSource {
    pub(super) owner_kind: SerializedTypeOwnerKind,
    pub(super) owner_type_id: u64,
    pub(super) source_id: ReferenceId,
}

impl ReferenceMutationSource {
    pub const fn script(owner_type_id: u64) -> Self {
        Self {
            owner_kind: SerializedTypeOwnerKind::Script,
            owner_type_id,
            source_id: ReferenceId::NULL,
        }
    }

    pub const fn reference(owner_type_id: u64, source_id: ReferenceId) -> Self {
        Self {
            owner_kind: SerializedTypeOwnerKind::Reference,
            owner_type_id,
            source_id,
        }
    }

    pub const fn owner_kind(self) -> SerializedTypeOwnerKind {
        self.owner_kind
    }

    pub const fn owner_type_id(self) -> u64 {
        self.owner_type_id
    }

    pub const fn source_id(self) -> ReferenceId {
        self.source_id
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReferencePayloadFingerprint {
    pub(super) low: u64,
    pub(super) high: u64,
}

impl ReferencePayloadFingerprint {
    pub const fn new(low: u64, high: u64) -> Self {
        Self { low, high }
    }

    pub const fn low(self) -> u64 {
        self.low
    }

    pub const fn high(self) -> u64 {
        self.high
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReferenceMutationRollback {
    pub(super) owner: ReferenceOwnerId,
    pub(super) revision: u64,
    pub(super) source: ReferenceMutationSource,
    pub(super) pre_payload_fingerprint: ReferencePayloadFingerprint,
    pub(super) post_payload_fingerprint: ReferencePayloadFingerprint,
    pub(super) adopted: Vec<AdoptedReference>,
}

impl ReferenceMutationRollback {
    pub fn new(
        owner: ReferenceOwnerId,
        revision: u64,
        source: ReferenceMutationSource,
        pre_payload_fingerprint: ReferencePayloadFingerprint,
        post_payload_fingerprint: ReferencePayloadFingerprint,
        adopted: Vec<AdoptedReference>,
    ) -> Self {
        Self {
            owner,
            revision,
            source,
            pre_payload_fingerprint,
            post_payload_fingerprint,
            adopted,
        }
    }

    pub const fn owner(&self) -> ReferenceOwnerId {
        self.owner
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub const fn source(&self) -> ReferenceMutationSource {
        self.source
    }

    pub const fn pre_payload_fingerprint(&self) -> ReferencePayloadFingerprint {
        self.pre_payload_fingerprint
    }

    pub const fn post_payload_fingerprint(&self) -> ReferencePayloadFingerprint {
        self.post_payload_fingerprint
    }

    pub fn adopted(&self) -> &[AdoptedReference] {
        &self.adopted
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReferenceMutation {
    pub(super) payload: ReferencePayload,
    pub(super) adopted: Vec<AdoptedReference>,
    pub(super) rollback: ReferenceMutationRollback,
}

impl ReferenceMutation {
    pub fn payload(&self) -> &ReferencePayload {
        &self.payload
    }

    pub fn adopted(&self) -> &[AdoptedReference] {
        &self.adopted
    }

    pub fn rollback(&self) -> &ReferenceMutationRollback {
        &self.rollback
    }

    pub fn into_parts(self) -> (ReferencePayload, Vec<AdoptedReference>, ReferenceMutationRollback) {
        (self.payload, self.adopted, self.rollback)
    }
}

impl AdoptedReference {
    pub const fn new(local_id: u64, id: ReferenceId, concrete_type_id: u64, layout_id: ReferenceLayoutId) -> Self {
        Self {
            local_id,
            id,
            concrete_type_id,
            layout_id,
        }
    }

    pub const fn local_id(&self) -> u64 {
        self.local_id
    }

    pub const fn id(&self) -> ReferenceId {
        self.id
    }

    pub const fn concrete_type_id(&self) -> u64 {
        self.concrete_type_id
    }

    pub const fn layout_id(&self) -> ReferenceLayoutId {
        self.layout_id
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReferenceEntry {
    pub(super) concrete_type_id: u64,
    pub(super) layout_id: ReferenceLayoutId,
    pub(super) payload: ReferencePayload,
    pub(super) links: Vec<ReferenceLink>,
    pub(super) gc_handle: GCHandle,
    pub(super) owner_revision: u64,
    pub(super) fixed_revision: u64,
    pub(super) dynamic_revisions: BTreeMap<String, u64>,
    pub(super) dynamic_reference_indexes: BTreeMap<String, Vec<ReferenceFieldIndexEntry>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReferenceFieldIndexEntry {
    byte_offset: u32,
    target: ReferenceId,
    storage: ReferenceEdgeStorage,
}

impl ReferenceFieldIndexEntry {
    pub const fn byte_offset(self) -> u32 {
        self.byte_offset
    }

    pub const fn target(self) -> ReferenceId {
        self.target
    }

    pub const fn storage(self) -> ReferenceEdgeStorage {
        self.storage
    }
}

impl ReferenceEntry {
    pub const fn concrete_type_id(&self) -> u64 {
        self.concrete_type_id
    }

    pub const fn layout_id(&self) -> ReferenceLayoutId {
        self.layout_id
    }

    pub fn payload(&self) -> &ReferencePayload {
        &self.payload
    }

    pub fn fixed(&self) -> &[u8] {
        self.payload.fixed()
    }

    pub fn fixed_mut(&mut self) -> &mut [u8] {
        &mut self.payload.fixed
    }

    pub fn dynamic(&self) -> &BTreeMap<String, Vec<u8>> {
        self.payload.dynamic()
    }

    pub fn links(&self) -> &[ReferenceLink] {
        &self.links
    }

    pub const fn gc_handle(&self) -> GCHandle {
        self.gc_handle
    }

    pub const fn owner_revision(&self) -> u64 {
        self.owner_revision
    }

    pub const fn fixed_revision(&self) -> u64 {
        self.fixed_revision
    }

    pub fn dynamic_revision(&self, field_name: &str) -> Option<u64> {
        self.dynamic_revisions.get(field_name).copied()
    }

    pub fn dynamic_revisions(&self) -> &BTreeMap<String, u64> {
        &self.dynamic_revisions
    }

    pub fn dynamic_reference_index(&self, field_name: &str) -> Option<&[ReferenceFieldIndexEntry]> {
        self.dynamic_reference_indexes.get(field_name).map(Vec::as_slice)
    }
}

pub(super) fn build_dynamic_reference_indexes(
    links: &[ReferenceLink],
) -> Result<BTreeMap<String, Vec<ReferenceFieldIndexEntry>>, ReferenceTableError> {
    let mut indexes = BTreeMap::<String, Vec<ReferenceFieldIndexEntry>>::new();
    for link in links {
        let ReferenceEdgeSlot::Dynamic { field, .. } = link.slot() else {
            continue;
        };
        let byte_offset = u32::try_from(link.byte_offset()).map_err(|_| {
            ReferenceTableError::InvalidSchema("dynamic reference byte offset exceeds packet index range".to_owned())
        })?;
        indexes
            .entry(field.clone())
            .or_default()
            .push(ReferenceFieldIndexEntry {
                byte_offset,
                target: link.target(),
                storage: link.storage(),
            });
    }
    for entries in indexes.values_mut() {
        entries.sort_by_key(|entry| entry.byte_offset);
    }
    Ok(indexes)
}
