use std::cmp::Ordering as CmpOrdering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::world::World;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::field_map::{
    array_get_element_slice, dynamic_toml_to_binary, element_fixed_size, try_apply_toml_to_blob,
    validate_dynamic_field_payload, AggregateLeaf, DynamicFieldEntry, DynamicFieldKind,
    DynamicReferenceRole, FieldBlobEntry, FieldMapResource, ReferenceFieldRole,
    SerializedTypeOwnerKind, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR,
    DYNAMIC_TAG_F32, DYNAMIC_TAG_F64, DYNAMIC_TAG_I16, DYNAMIC_TAG_I32, DYNAMIC_TAG_I64,
    DYNAMIC_TAG_I8, DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_STRING, DYNAMIC_TAG_U16, DYNAMIC_TAG_U32,
    DYNAMIC_TAG_U64, DYNAMIC_TAG_U8, DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3, DYNAMIC_TAG_VECTOR4,
    FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF, FIELD_TAG_REFERENCE_RID,
};
use crate::script_host::GCHandle;

mod network;
pub use network::*;

pub const MAX_REFERENCE_ID: u64 = i64::MAX as u64;
pub const DETACHED_REFERENCE_EXTERNAL_FLAG: u64 = 1 << 63;

static NEXT_REFERENCE_OWNER_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub struct ReferenceId(u64);

impl ReferenceId {
    pub const NULL: Self = Self(0);

    pub fn new(value: u64) -> Result<Self, ReferenceTableError> {
        if value > i64::MAX as u64 {
            return Err(ReferenceTableError::ReferenceIdOutOfRange(value));
        }
        Ok(Self(value))
    }

    pub const fn get(self) -> u64 {
        self.0
    }

    pub const fn is_null(self) -> bool {
        self.0 == 0
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ReferenceOwnerId(u64);

impl ReferenceOwnerId {
    pub fn new(value: u64) -> Result<Self, ReferenceTableError> {
        if value == 0 {
            return Err(ReferenceTableError::NullReferenceOwnerId);
        }
        Ok(Self(value))
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

fn mint_reference_owner_id() -> ReferenceOwnerId {
    let value = NEXT_REFERENCE_OWNER_ID
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
            current.checked_add(1).filter(|next| *next != 0)
        })
        .expect("reference table owner ID space exhausted");
    ReferenceOwnerId(value)
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ReferenceLayoutId(u64);

impl ReferenceLayoutId {
    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[repr(transparent)]
pub struct ReferenceSchemaDigest(u128);

impl ReferenceSchemaDigest {
    pub const fn new(value: u128) -> Self {
        Self(value)
    }

    pub const fn get(self) -> u128 {
        self.0
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ReferenceEdgeSlot {
    Fixed {
        field: String,
        offset: u16,
    },
    Dynamic {
        field: String,
        index: Option<u32>,
        aggregate_path: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReferenceEdgeStorage {
    Direct,
    Array,
    List,
    Set,
    DictionaryValue,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReferenceLink {
    slot: ReferenceEdgeSlot,
    storage: ReferenceEdgeStorage,
    target: ReferenceId,
    contract_id: usize,
    byte_offset: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReferencePayloadRole {
    link: ReferenceLink,
    contract: ReferenceRoleContract,
}

impl ReferencePayloadRole {
    pub fn slot(&self) -> &ReferenceEdgeSlot {
        self.link.slot()
    }

    pub const fn storage(&self) -> ReferenceEdgeStorage {
        self.link.storage()
    }

    pub const fn target(&self) -> ReferenceId {
        self.link.target()
    }

    pub const fn byte_offset(&self) -> usize {
        self.link.byte_offset()
    }

    pub const fn contract(&self) -> &ReferenceRoleContract {
        &self.contract
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReferenceOwnerRoleContract {
    field_name: String,
    role: ReferenceFieldRole,
    contract: ReferenceRoleContract,
}

impl ReferenceOwnerRoleContract {
    pub fn field_name(&self) -> &str {
        &self.field_name
    }

    pub fn role(&self) -> &ReferenceFieldRole {
        &self.role
    }

    pub const fn contract(&self) -> &ReferenceRoleContract {
        &self.contract
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReferenceRoleReplacement {
    Null,
    Reference {
        id: ReferenceId,
        concrete_type_id: u64,
    },
}

impl ReferenceLink {
    pub fn slot(&self) -> &ReferenceEdgeSlot {
        &self.slot
    }

    pub const fn storage(&self) -> ReferenceEdgeStorage {
        self.storage
    }

    pub const fn target(&self) -> ReferenceId {
        self.target
    }

    pub const fn byte_offset(&self) -> usize {
        self.byte_offset
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReferenceImplementation {
    concrete_type_id: u64,
    layout_id: ReferenceLayoutId,
}

impl ReferenceImplementation {
    pub const fn concrete_type_id(&self) -> u64 {
        self.concrete_type_id
    }

    pub const fn layout_id(&self) -> ReferenceLayoutId {
        self.layout_id
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReferenceRoot {
    owner: ReferenceOwnerId,
    id: ReferenceId,
}

impl ReferenceRoot {
    pub const fn owner(&self) -> ReferenceOwnerId {
        self.owner
    }

    pub const fn id(&self) -> ReferenceId {
        self.id
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReferenceMark {
    owner: ReferenceOwnerId,
    revision: u64,
    reachable: BTreeSet<ReferenceId>,
}

impl ReferenceMark {
    pub const fn owner(&self) -> ReferenceOwnerId {
        self.owner
    }

    pub fn is_reachable(&self, id: ReferenceId) -> bool {
        self.reachable.contains(&id)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CollectedReference {
    id: ReferenceId,
    entry: ReferenceEntry,
}

impl CollectedReference {
    pub const fn id(&self) -> ReferenceId {
        self.id
    }

    pub fn entry(&self) -> &ReferenceEntry {
        &self.entry
    }

    pub fn into_entry(self) -> ReferenceEntry {
        self.entry
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DrainedReferenceHandle {
    id: ReferenceId,
    concrete_type_id: u64,
    layout_id: ReferenceLayoutId,
    gc_handle: GCHandle,
}

impl DrainedReferenceHandle {
    pub const fn id(&self) -> ReferenceId {
        self.id
    }

    pub const fn concrete_type_id(&self) -> u64 {
        self.concrete_type_id
    }

    pub const fn layout_id(&self) -> ReferenceLayoutId {
        self.layout_id
    }

    pub const fn gc_handle(&self) -> GCHandle {
        self.gc_handle
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ReferencePayload {
    fixed: Vec<u8>,
    dynamic: BTreeMap<String, Vec<u8>>,
}

impl ReferencePayload {
    pub fn new(fixed: Vec<u8>, dynamic: BTreeMap<String, Vec<u8>>) -> Self {
        Self { fixed, dynamic }
    }

    pub fn fixed(&self) -> &[u8] {
        &self.fixed
    }

    pub fn dynamic(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.dynamic
    }
}

pub fn encode_owner_payload_from_toml(
    layout: &FieldBlobEntry,
    table: &toml::Table,
) -> Result<ReferencePayload, String> {
    let mut fixed = layout.default_blob.clone();
    try_apply_toml_to_blob(table, &layout.fields, &mut fixed)?;
    let mut dynamic = BTreeMap::new();
    for field in &layout.dynamic_fields {
        let bytes = match owner_table_value(table, &field.name) {
            Some(value) => dynamic_toml_to_binary(value, field)
                .ok_or_else(|| format!("field {:?} has invalid dynamic payload", field.name))?,
            None => layout
                .dynamic_defaults
                .iter()
                .find(|default| default.name == field.name)
                .map(|default| default.bytes.clone())
                .ok_or_else(|| format!("field {:?} has no declaration default", field.name))?,
        };
        dynamic.insert(field.name.clone(), bytes);
    }
    Ok(ReferencePayload::new(fixed, dynamic))
}

fn owner_table_value<'a>(table: &'a toml::Table, path: &str) -> Option<&'a toml::Value> {
    if let Some(value) = table.get(path) {
        return Some(value);
    }
    let mut segments = path.split('.');
    let mut value = table.get(segments.next()?)?;
    for segment in segments {
        value = value.as_table()?.get(segment)?;
    }
    Some(value)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DetachedReferenceNode {
    concrete_type_id: u64,
    payload: ReferencePayload,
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
    local_id: u64,
    id: ReferenceId,
    concrete_type_id: u64,
    layout_id: ReferenceLayoutId,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReferenceMutationPatch {
    field_name: String,
    expected: Vec<u8>,
    replacement: Vec<u8>,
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
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    source_id: ReferenceId,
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
    low: u64,
    high: u64,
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
    owner: ReferenceOwnerId,
    revision: u64,
    source: ReferenceMutationSource,
    pre_payload_fingerprint: ReferencePayloadFingerprint,
    post_payload_fingerprint: ReferencePayloadFingerprint,
    adopted: Vec<AdoptedReference>,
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
    payload: ReferencePayload,
    adopted: Vec<AdoptedReference>,
    rollback: ReferenceMutationRollback,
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

    pub fn into_parts(
        self,
    ) -> (
        ReferencePayload,
        Vec<AdoptedReference>,
        ReferenceMutationRollback,
    ) {
        (self.payload, self.adopted, self.rollback)
    }
}

impl AdoptedReference {
    pub const fn new(
        local_id: u64,
        id: ReferenceId,
        concrete_type_id: u64,
        layout_id: ReferenceLayoutId,
    ) -> Self {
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
    concrete_type_id: u64,
    layout_id: ReferenceLayoutId,
    payload: ReferencePayload,
    links: Vec<ReferenceLink>,
    gc_handle: GCHandle,
    owner_revision: u64,
    fixed_revision: u64,
    dynamic_revisions: BTreeMap<String, u64>,
    dynamic_reference_indexes: BTreeMap<String, Vec<ReferenceFieldIndexEntry>>,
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
        self.dynamic_reference_indexes
            .get(field_name)
            .map(Vec::as_slice)
    }
}

fn build_dynamic_reference_indexes(
    links: &[ReferenceLink],
) -> Result<BTreeMap<String, Vec<ReferenceFieldIndexEntry>>, ReferenceTableError> {
    let mut indexes = BTreeMap::<String, Vec<ReferenceFieldIndexEntry>>::new();
    for link in links {
        let ReferenceEdgeSlot::Dynamic { field, .. } = link.slot() else {
            continue;
        };
        let byte_offset = u32::try_from(link.byte_offset()).map_err(|_| {
            ReferenceTableError::InvalidSchema(
                "dynamic reference byte offset exceeds packet index range".to_owned(),
            )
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReferenceRoleContract {
    declared_type: String,
    implementations: BTreeMap<u64, ReferenceImplementation>,
}

impl ReferenceRoleContract {
    pub fn declared_type(&self) -> &str {
        &self.declared_type
    }

    pub fn implementations(&self) -> impl ExactSizeIterator<Item = &ReferenceImplementation> {
        self.implementations.values()
    }

    pub fn accepts(&self, concrete_type_id: u64) -> bool {
        self.implementations.contains_key(&concrete_type_id)
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct ReferenceBindingKey {
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    field_name: String,
    role: ReferenceFieldRole,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ReferenceTypeLayout {
    canonical_type_id: u64,
    layout_id: ReferenceLayoutId,
    canonical_signature: Vec<u8>,
    full_name: String,
    factory_eligible: bool,
    field_blob: FieldBlobEntry,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReferenceSchema {
    owner_layouts: HashMap<(SerializedTypeOwnerKind, u64), FieldBlobEntry>,
    reference_layouts: BTreeMap<u64, ReferenceTypeLayout>,
    reference_aliases: HashMap<u64, u64>,
    contracts: Vec<ReferenceRoleContract>,
    bindings: HashMap<ReferenceBindingKey, usize>,
    build_error: Option<String>,
}

impl ReferenceSchema {
    pub(crate) fn empty() -> Self {
        Self {
            owner_layouts: HashMap::new(),
            reference_layouts: BTreeMap::new(),
            reference_aliases: HashMap::new(),
            contracts: Vec::new(),
            bindings: HashMap::new(),
            build_error: None,
        }
    }

    pub(crate) fn from_field_map(resource: &FieldMapResource) -> Self {
        let mut schema = Self::empty();
        if let Some(error) = resource.script_metadata_error() {
            schema.build_error = Some(error.to_owned());
        }
        if let Some(error) = resource.reference_metadata_error() {
            schema.build_error.get_or_insert_with(|| error.to_owned());
        }
        let mut fingerprint_signatures = HashMap::<u64, Vec<u8>>::new();

        for entry in resource.script_types() {
            schema.owner_layouts.insert(
                (SerializedTypeOwnerKind::Script, entry.type_id),
                entry.clone(),
            );
            for alias in &entry.type_aliases {
                schema
                    .owner_layouts
                    .insert((SerializedTypeOwnerKind::Script, *alias), entry.clone());
            }
        }

        for entry in resource.reference_types() {
            let canonical_type_id = entry.field_blob.type_id;
            let shipped_layout_id = ReferenceLayoutId(entry.field_blob.layout_fingerprint);
            let (layout_id, canonical_signature) = match reference_layout_fingerprint(
                resource, entry,
            ) {
                Ok((computed_layout_id, signature)) => {
                    if shipped_layout_id.get() == 0 {
                        schema.build_error.get_or_insert_with(|| {
                            format!(
                                "reference type {:?} ships reserved zero layout fingerprint",
                                entry.full_name
                            )
                        });
                        (ReferenceLayoutId(0), Vec::new())
                    } else if computed_layout_id != shipped_layout_id {
                        schema.build_error.get_or_insert_with(|| {
                            format!(
                                "reference type {:?} ships layout fingerprint {:#018x}, computed {:#018x}",
                                entry.full_name,
                                shipped_layout_id.get(),
                                computed_layout_id.get()
                            )
                        });
                        (ReferenceLayoutId(0), Vec::new())
                    } else {
                        if let Err(error) = record_layout_signature(
                            &mut fingerprint_signatures,
                            shipped_layout_id,
                            signature.clone(),
                            &entry.full_name,
                        ) {
                            schema.build_error.get_or_insert(error);
                        }
                        (shipped_layout_id, signature)
                    }
                }
                Err(error) => {
                    schema.build_error.get_or_insert(error);
                    (ReferenceLayoutId(0), Vec::new())
                }
            };
            let layout = ReferenceTypeLayout {
                canonical_type_id,
                layout_id,
                canonical_signature,
                full_name: entry.full_name.clone(),
                factory_eligible: entry.factory_eligible,
                field_blob: entry.field_blob.clone(),
            };
            schema.owner_layouts.insert(
                (SerializedTypeOwnerKind::Reference, canonical_type_id),
                entry.field_blob.clone(),
            );
            for alias in &entry.field_blob.type_aliases {
                schema.reference_aliases.insert(*alias, canonical_type_id);
                schema.owner_layouts.insert(
                    (SerializedTypeOwnerKind::Reference, *alias),
                    entry.field_blob.clone(),
                );
            }
            schema.reference_layouts.insert(canonical_type_id, layout);
        }

        schema.contracts = resource
            .reference_contracts()
            .map(|contract| {
                let implementations = contract
                    .implementers
                    .iter()
                    .map(|implementer| {
                        let canonical_type_id = schema
                            .canonical_reference_type_id(implementer.type_id)
                            .unwrap_or(implementer.type_id);
                        (
                            canonical_type_id,
                            ReferenceImplementation {
                                concrete_type_id: canonical_type_id,
                                layout_id: schema
                                    .reference_layout(canonical_type_id)
                                    .map(|layout| layout.layout_id)
                                    .unwrap_or(ReferenceLayoutId(0)),
                            },
                        )
                    })
                    .collect();
                ReferenceRoleContract {
                    declared_type: contract.declared_type.clone(),
                    implementations,
                }
            })
            .collect();

        for binding in resource.reference_bindings() {
            schema.bindings.insert(
                ReferenceBindingKey {
                    owner_kind: binding.owner_kind,
                    owner_type_id: binding.owner_type_id,
                    field_name: binding.field_name.clone(),
                    role: binding.role.clone(),
                },
                usize::from(binding.contract_id.0),
            );
        }

        if let Err(error) = validate_reference_schema_graph(resource, &schema) {
            schema.build_error.get_or_insert(error);
        }

        schema
    }

    pub fn is_empty(&self) -> bool {
        self.reference_layouts.is_empty() && self.bindings.is_empty()
    }

    pub fn canonical_network_digest(&self) -> Result<ReferenceSchemaDigest, ReferenceTableError> {
        self.ensure_valid()?;

        let contract_signatures = self
            .contracts
            .iter()
            .map(reference_contract_signature)
            .collect::<Result<Vec<_>, _>>()?;
        let mut canonical_contracts = contract_signatures.iter().collect::<Vec<_>>();
        canonical_contracts.sort_unstable();

        let mut bytes = Vec::new();
        push_network_string(&mut bytes, "acacia-reference-schema-v1")?;

        push_network_len(&mut bytes, self.reference_layouts.len())?;
        for layout in self.reference_layouts.values() {
            bytes.extend_from_slice(&layout.canonical_type_id.to_le_bytes());
            bytes.extend_from_slice(&layout.layout_id.get().to_le_bytes());
            push_network_bytes(&mut bytes, &layout.canonical_signature)?;
            push_network_string(&mut bytes, &layout.full_name)?;
            bytes.push(u8::from(layout.factory_eligible));
        }

        let mut aliases = self.reference_aliases.iter().collect::<Vec<_>>();
        aliases.sort_unstable_by_key(|(alias, canonical)| (**alias, **canonical));
        push_network_len(&mut bytes, aliases.len())?;
        for (alias, canonical) in aliases {
            bytes.extend_from_slice(&alias.to_le_bytes());
            bytes.extend_from_slice(&canonical.to_le_bytes());
        }

        push_network_len(&mut bytes, canonical_contracts.len())?;
        for contract in canonical_contracts {
            push_network_bytes(&mut bytes, contract)?;
        }

        let mut bindings = self.bindings.iter().collect::<Vec<_>>();
        bindings.sort_unstable_by(|(left, _), (right, _)| {
            reference_binding_sort_key(left).cmp(&reference_binding_sort_key(right))
        });
        push_network_len(&mut bytes, bindings.len())?;
        for (key, contract_id) in bindings {
            push_reference_binding_key(&mut bytes, key)?;
            let contract = contract_signatures.get(*contract_id).ok_or_else(|| {
                ReferenceTableError::InvalidSchema(format!(
                    "reference binding for {:?} type {:#018x} field {:?} names absent contract {contract_id}",
                    key.owner_kind, key.owner_type_id, key.field_name
                ))
            })?;
            push_network_bytes(&mut bytes, contract)?;
        }

        let mut hasher = xxhash_rust::xxh3::Xxh3::new();
        hasher.update(&bytes);
        Ok(ReferenceSchemaDigest(hasher.digest128()))
    }

    pub fn reference_layout_id(&self, concrete_type_id: u64) -> Option<ReferenceLayoutId> {
        self.reference_layout(concrete_type_id)
            .map(|layout| layout.layout_id)
    }

    pub fn reference_type_name(&self, concrete_type_id: u64) -> Option<&str> {
        self.reference_layout(concrete_type_id)
            .map(|layout| layout.full_name.as_str())
    }

    pub fn canonicalize_reference_payload(
        &self,
        concrete_type_id: u64,
        payload: &ReferencePayload,
    ) -> Result<(u64, ReferencePayload), ReferenceTableError> {
        self.ensure_valid()?;
        let layout = self
            .reference_layout(concrete_type_id)
            .ok_or(ReferenceTableError::UnknownConcreteType(concrete_type_id))?;
        let canonical_type_id = layout.canonical_type_id;
        let mut canonical_dynamic = BTreeMap::new();
        let mut sources = BTreeMap::<String, String>::new();

        for (authored_name, bytes) in payload.dynamic() {
            let mut matches = layout.field_blob.dynamic_fields.iter().filter(|field| {
                field.name == *authored_name
                    || field.aliases.iter().any(|alias| alias == authored_name)
            });
            let field =
                matches
                    .next()
                    .ok_or_else(|| ReferenceTableError::UnexpectedDynamicField {
                        owner_kind: SerializedTypeOwnerKind::Reference,
                        owner_type_id: canonical_type_id,
                        field_name: authored_name.clone(),
                    })?;
            if matches.next().is_some() {
                return Err(ReferenceTableError::InvalidSchema(format!(
                    "reference type {:?} dynamic key {:?} resolves to multiple canonical fields",
                    layout.full_name, authored_name
                )));
            }
            if let Some(previous) = sources.insert(field.name.clone(), authored_name.clone()) {
                return Err(ReferenceTableError::DynamicFieldAliasConflict {
                    owner_type_id: canonical_type_id,
                    field_name: field.name.clone(),
                    first: previous,
                    second: authored_name.clone(),
                });
            }
            canonical_dynamic.insert(field.name.clone(), bytes.clone());
        }

        let canonical = ReferencePayload::new(payload.fixed().to_vec(), canonical_dynamic);
        self.validate_owner_payload(
            SerializedTypeOwnerKind::Reference,
            canonical_type_id,
            &canonical,
        )?;
        Ok((canonical_type_id, canonical))
    }

    pub fn dynamic_field_contains_reference(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: &str,
    ) -> Result<bool, ReferenceTableError> {
        let layout = self.owner_layout(owner_kind, owner_type_id).ok_or(
            ReferenceTableError::UnknownSerializedType {
                owner_kind,
                owner_type_id,
            },
        )?;
        layout
            .dynamic_fields
            .iter()
            .find(|field| field.name == field_name)
            .map(DynamicFieldEntry::contains_reference_rid)
            .ok_or_else(|| ReferenceTableError::UnknownMutationField {
                owner_kind,
                owner_type_id,
                field_name: field_name.to_owned(),
            })
    }

    pub fn owner_payload_reference_roles(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        payload: &ReferencePayload,
    ) -> Result<Vec<ReferencePayloadRole>, ReferenceTableError> {
        let links = self.validate_owner_payload(owner_kind, owner_type_id, payload)?;
        links
            .into_iter()
            .map(|link| {
                let contract = self
                    .contracts
                    .get(link.contract_id)
                    .cloned()
                    .ok_or_else(|| {
                        ReferenceTableError::InvalidSchema(format!(
                            "reference payload role {:?} names absent contract {}",
                            link.slot, link.contract_id
                        ))
                    })?;
                Ok(ReferencePayloadRole { link, contract })
            })
            .collect()
    }

    pub fn owner_reference_role_contracts(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
    ) -> Result<Vec<ReferenceOwnerRoleContract>, ReferenceTableError> {
        self.ensure_valid()?;
        let canonical_owner_type_id = self.canonical_owner_type_id(owner_kind, owner_type_id)?;
        let mut roles = self
            .bindings
            .iter()
            .filter(|(key, _)| {
                key.owner_kind == owner_kind && key.owner_type_id == canonical_owner_type_id
            })
            .map(|(key, contract_id)| {
                let contract = self.contracts.get(*contract_id).cloned().ok_or_else(|| {
                    ReferenceTableError::InvalidSchema(format!(
                        "reference binding for {owner_kind:?} type {canonical_owner_type_id:#018x} field {:?} names absent contract {contract_id}",
                        key.field_name
                    ))
                })?;
                Ok(ReferenceOwnerRoleContract {
                    field_name: key.field_name.clone(),
                    role: key.role.clone(),
                    contract,
                })
            })
            .collect::<Result<Vec<_>, ReferenceTableError>>()?;
        roles.sort_by(|left, right| {
            left.field_name.cmp(&right.field_name).then_with(|| {
                reference_field_role_sort_key(&left.role)
                    .cmp(&reference_field_role_sort_key(&right.role))
            })
        });
        Ok(roles)
    }

    pub fn present_owner_reference_targets(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        payload: &ReferencePayload,
    ) -> Result<Vec<ReferenceId>, ReferenceTableError> {
        Ok(self
            .validate_owner_payload_inner(owner_kind, owner_type_id, payload, false)?
            .into_iter()
            .map(|link| link.target)
            .filter(|target| !target.is_null())
            .collect())
    }

    pub fn replace_owner_payload_reference(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        payload: &ReferencePayload,
        slot: &ReferenceEdgeSlot,
        replacement: ReferenceRoleReplacement,
    ) -> Result<ReferencePayload, ReferenceTableError> {
        let links = self.validate_owner_payload(owner_kind, owner_type_id, payload)?;
        let mut matches = links.iter().filter(|link| link.slot() == slot);
        let link = matches.next().ok_or_else(|| {
            ReferenceTableError::InvalidSchema(format!(
                "{owner_kind:?} type {owner_type_id:#018x} payload has no reference role {slot:?}"
            ))
        })?;
        if matches.next().is_some() {
            return Err(ReferenceTableError::InvalidSchema(format!(
                "{owner_kind:?} type {owner_type_id:#018x} payload repeats reference role {slot:?}"
            )));
        }
        let contract = self.contracts.get(link.contract_id).ok_or_else(|| {
            ReferenceTableError::InvalidSchema(format!(
                "reference payload role {slot:?} names absent contract {}",
                link.contract_id
            ))
        })?;
        let replacement_id = match replacement {
            ReferenceRoleReplacement::Null => ReferenceId::NULL,
            ReferenceRoleReplacement::Reference {
                id,
                concrete_type_id,
            } => {
                if id.is_null() {
                    return Err(ReferenceTableError::NullReferenceId);
                }
                let canonical_type_id = self
                    .canonical_reference_type_id(concrete_type_id)
                    .unwrap_or(concrete_type_id);
                if !contract.accepts(canonical_type_id) {
                    return Err(ReferenceTableError::ContractMismatch {
                        source_id: None,
                        slot: Box::new(slot.clone()),
                        target: id,
                        declared_type: contract.declared_type.clone().into_boxed_str(),
                        actual_type: self
                            .reference_type_name(canonical_type_id)
                            .map(str::to_owned)
                            .unwrap_or_else(|| format!("{canonical_type_id:#018x}"))
                            .into_boxed_str(),
                    });
                }
                id
            }
        };

        let mut replaced = payload.clone();
        let bytes = replacement_id.get().to_le_bytes();
        match link.slot() {
            ReferenceEdgeSlot::Fixed { .. } => write_role_rid(
                &mut replaced.fixed,
                link.byte_offset,
                &bytes,
                owner_kind,
                owner_type_id,
                slot,
            )?,
            ReferenceEdgeSlot::Dynamic { field, .. } => {
                let dynamic = replaced.dynamic.get_mut(field).ok_or_else(|| {
                    ReferenceTableError::MissingDynamicField {
                        owner_kind,
                        owner_type_id,
                        field_name: field.clone(),
                    }
                })?;
                write_role_rid(
                    dynamic,
                    link.byte_offset,
                    &bytes,
                    owner_kind,
                    owner_type_id,
                    slot,
                )?;
                let layout = self.owner_layout(owner_kind, owner_type_id).ok_or(
                    ReferenceTableError::UnknownSerializedType {
                        owner_kind,
                        owner_type_id,
                    },
                )?;
                let field_layout = layout
                    .dynamic_fields
                    .iter()
                    .find(|candidate| candidate.name == *field)
                    .ok_or_else(|| ReferenceTableError::UnknownMutationField {
                        owner_kind,
                        owner_type_id,
                        field_name: field.clone(),
                    })?;
                canonicalize_remapped_set(field_layout, dynamic)?;
            }
        }
        self.validate_owner_payload(owner_kind, owner_type_id, &replaced)?;
        Ok(replaced)
    }

    pub fn remap_owner_payload_references(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        payload: &ReferencePayload,
        mut remap: impl FnMut(ReferenceId) -> Result<ReferenceId, ReferenceTableError>,
    ) -> Result<ReferencePayload, ReferenceTableError> {
        self.ensure_valid()?;
        let layout = self.owner_layout(owner_kind, owner_type_id).ok_or(
            ReferenceTableError::UnknownSerializedType {
                owner_kind,
                owner_type_id,
            },
        )?;
        let canonical_owner_type_id = layout.type_id;
        self.validate_owner_payload(owner_kind, canonical_owner_type_id, payload)?;

        let mut remapped = payload.clone();
        for field in &layout.fields {
            if field.type_tag != FIELD_TAG_REFERENCE_RID {
                continue;
            }
            let start = usize::from(field.ecs_offset);
            remap_rid_at(&mut remapped.fixed, start, &mut |raw| {
                remap(ReferenceId::new(raw)?)
            })?;
        }

        for field in &layout.dynamic_fields {
            let bytes = remapped.dynamic.get_mut(&field.name).ok_or_else(|| {
                ReferenceTableError::MissingDynamicField {
                    owner_kind,
                    owner_type_id: canonical_owner_type_id,
                    field_name: field.name.clone(),
                }
            })?;
            let offsets =
                detached_dynamic_rid_offsets(owner_kind, canonical_owner_type_id, field, bytes)?;
            for offset in offsets {
                remap_rid_at(bytes, offset, &mut |raw| remap(ReferenceId::new(raw)?))?;
            }
            canonicalize_remapped_set(field, bytes)?;
        }

        self.validate_owner_payload(owner_kind, canonical_owner_type_id, &remapped)?;
        Ok(remapped)
    }

    fn canonical_reference_type_id(&self, type_id: u64) -> Option<u64> {
        self.reference_layouts
            .contains_key(&type_id)
            .then_some(type_id)
            .or_else(|| self.reference_aliases.get(&type_id).copied())
    }

    fn reference_layout(&self, type_id: u64) -> Option<&ReferenceTypeLayout> {
        let canonical_type_id = self.canonical_reference_type_id(type_id)?;
        self.reference_layouts.get(&canonical_type_id)
    }

    fn owner_layout(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
    ) -> Option<&FieldBlobEntry> {
        self.owner_layouts.get(&(owner_kind, owner_type_id))
    }

    fn contract_for(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: &str,
        role: ReferenceFieldRole,
    ) -> Result<(usize, &ReferenceRoleContract), ReferenceTableError> {
        let key = ReferenceBindingKey {
            owner_kind,
            owner_type_id,
            field_name: field_name.to_owned(),
            role,
        };
        let contract_id = self.bindings.get(&key).copied().ok_or_else(|| {
            ReferenceTableError::InvalidSchema(format!(
                "missing reference binding for {owner_kind:?} type {owner_type_id:#018x} field {field_name:?}"
            ))
        })?;
        let contract = self.contracts.get(contract_id).ok_or_else(|| {
            ReferenceTableError::InvalidSchema(format!(
                "reference binding for {owner_kind:?} type {owner_type_id:#018x} field {field_name:?} names absent contract {contract_id}"
            ))
        })?;
        Ok((contract_id, contract))
    }

    fn role_slot(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: &str,
        role: &ReferenceFieldRole,
    ) -> Result<(ReferenceEdgeSlot, ReferenceEdgeStorage), ReferenceTableError> {
        let layout = self.owner_layout(owner_kind, owner_type_id).ok_or(
            ReferenceTableError::UnknownSerializedType {
                owner_kind,
                owner_type_id,
            },
        )?;
        match role {
            ReferenceFieldRole::Fixed => {
                let field = layout
                    .fields
                    .iter()
                    .find(|field| {
                        field.name == field_name && field.type_tag == FIELD_TAG_REFERENCE_RID
                    })
                    .ok_or_else(|| {
                        ReferenceTableError::InvalidSchema(format!(
                            "{owner_kind:?} type {owner_type_id:#018x} has no fixed RID field {field_name:?}"
                        ))
                    })?;
                Ok((
                    ReferenceEdgeSlot::Fixed {
                        field: field.name.clone(),
                        offset: field.ecs_offset,
                    },
                    ReferenceEdgeStorage::Direct,
                ))
            }
            ReferenceFieldRole::Dynamic { aggregate_path, .. } => {
                let field = layout
                    .dynamic_fields
                    .iter()
                    .find(|field| field.name == field_name)
                    .ok_or_else(|| {
                        ReferenceTableError::InvalidSchema(format!(
                            "{owner_kind:?} type {owner_type_id:#018x} has no dynamic RID field {field_name:?}"
                        ))
                    })?;
                let storage = match field.kind {
                    DynamicFieldKind::Scalar => ReferenceEdgeStorage::Direct,
                    DynamicFieldKind::Array => ReferenceEdgeStorage::Array,
                    DynamicFieldKind::List => ReferenceEdgeStorage::List,
                    DynamicFieldKind::Set => ReferenceEdgeStorage::Set,
                    DynamicFieldKind::Dictionary => ReferenceEdgeStorage::DictionaryValue,
                };
                Ok((
                    ReferenceEdgeSlot::Dynamic {
                        field: field.name.clone(),
                        index: None,
                        aggregate_path: aggregate_path.clone(),
                    },
                    storage,
                ))
            }
        }
    }

    fn build_reference_entry(
        &self,
        concrete_type_id: u64,
        payload: ReferencePayload,
        gc_handle: GCHandle,
    ) -> Result<ReferenceEntry, ReferenceTableError> {
        self.ensure_valid()?;
        let layout = self
            .reference_layout(concrete_type_id)
            .ok_or(ReferenceTableError::UnknownConcreteType(concrete_type_id))?;
        if !layout.factory_eligible {
            return Err(ReferenceTableError::ReferenceTypeNotFactoryEligible {
                concrete_type_id: layout.canonical_type_id,
                full_name: layout.full_name.clone(),
            });
        }
        let links = self.validate_owner_payload(
            SerializedTypeOwnerKind::Reference,
            layout.canonical_type_id,
            &payload,
        )?;
        let dynamic_revisions = payload
            .dynamic
            .keys()
            .map(|name| (name.clone(), 1))
            .collect();
        let dynamic_reference_indexes = build_dynamic_reference_indexes(&links)?;
        Ok(ReferenceEntry {
            concrete_type_id: layout.canonical_type_id,
            layout_id: layout.layout_id,
            payload,
            links,
            gc_handle,
            owner_revision: 1,
            fixed_revision: 1,
            dynamic_revisions,
            dynamic_reference_indexes,
        })
    }

    fn default_reference_payload(
        &self,
        concrete_type_id: u64,
    ) -> Result<ReferencePayload, ReferenceTableError> {
        self.ensure_valid()?;
        let layout = self
            .reference_layout(concrete_type_id)
            .ok_or(ReferenceTableError::UnknownConcreteType(concrete_type_id))?;
        let mut dynamic = BTreeMap::new();
        for field in &layout.field_blob.dynamic_fields {
            let default = layout
                .field_blob
                .dynamic_defaults
                .iter()
                .find(|default| default.name == field.name)
                .ok_or_else(|| {
                    ReferenceTableError::InvalidSchema(format!(
                        "reference type {:?} has no default payload for dynamic field {:?}",
                        layout.full_name, field.name
                    ))
                })?;
            dynamic.insert(field.name.clone(), default.bytes.clone());
        }
        Ok(ReferencePayload::new(
            layout.field_blob.default_blob.clone(),
            dynamic,
        ))
    }

    fn remap_detached_payload(
        &self,
        concrete_type_id: u64,
        payload: &ReferencePayload,
        mut remap: impl FnMut(u64) -> Result<ReferenceId, ReferenceTableError>,
    ) -> Result<ReferencePayload, ReferenceTableError> {
        self.ensure_valid()?;
        let layout = self
            .reference_layout(concrete_type_id)
            .ok_or(ReferenceTableError::UnknownConcreteType(concrete_type_id))?;
        let mut remapped = payload.clone();
        let expected_fixed = usize::try_from(layout.field_blob.blob_size).map_err(|_| {
            ReferenceTableError::InvalidSchema(format!(
                "reference type {:?} fixed blob size is not addressable",
                layout.full_name
            ))
        })?;
        if remapped.fixed.len() != expected_fixed {
            return Err(ReferenceTableError::FixedPayloadSize {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: layout.canonical_type_id,
                expected: expected_fixed,
                actual: remapped.fixed.len(),
            });
        }

        for field in &layout.field_blob.fields {
            if field.type_tag != FIELD_TAG_REFERENCE_RID {
                continue;
            }
            let start = usize::from(field.ecs_offset);
            remap_rid_at(&mut remapped.fixed, start, &mut remap)?;
        }

        for field in &layout.field_blob.dynamic_fields {
            let bytes = remapped.dynamic.get_mut(&field.name).ok_or_else(|| {
                ReferenceTableError::MissingDynamicField {
                    owner_kind: SerializedTypeOwnerKind::Reference,
                    owner_type_id: layout.canonical_type_id,
                    field_name: field.name.clone(),
                }
            })?;
            let offsets = detached_dynamic_rid_offsets(
                SerializedTypeOwnerKind::Reference,
                layout.canonical_type_id,
                field,
                bytes,
            )?;
            for offset in offsets {
                remap_rid_at(bytes, offset, &mut remap)?;
            }
            canonicalize_remapped_set(field, bytes)?;
        }

        Ok(remapped)
    }

    fn validate_owner_payload(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        payload: &ReferencePayload,
    ) -> Result<Vec<ReferenceLink>, ReferenceTableError> {
        self.validate_owner_payload_inner(owner_kind, owner_type_id, payload, true)
    }

    fn validate_owner_payload_inner(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        payload: &ReferencePayload,
        require_all_dynamic: bool,
    ) -> Result<Vec<ReferenceLink>, ReferenceTableError> {
        self.ensure_valid()?;
        let layout = self.owner_layout(owner_kind, owner_type_id).ok_or(
            ReferenceTableError::UnknownSerializedType {
                owner_kind,
                owner_type_id,
            },
        )?;
        let canonical_owner_type_id = layout.type_id;
        let expected_fixed = usize::try_from(layout.blob_size).map_err(|_| {
            ReferenceTableError::InvalidSchema(format!(
                "{owner_kind:?} type {owner_type_id:#018x} fixed blob size is not addressable"
            ))
        })?;
        if payload.fixed.len() != expected_fixed {
            return Err(ReferenceTableError::FixedPayloadSize {
                owner_kind,
                owner_type_id,
                expected: expected_fixed,
                actual: payload.fixed.len(),
            });
        }

        for field_name in payload.dynamic.keys() {
            if !layout
                .dynamic_fields
                .iter()
                .any(|field| field.name == *field_name)
            {
                return Err(ReferenceTableError::UnexpectedDynamicField {
                    owner_kind,
                    owner_type_id,
                    field_name: field_name.clone(),
                });
            }
        }

        let mut links = Vec::new();
        for field in &layout.fields {
            if field.type_tag != FIELD_TAG_REFERENCE_RID {
                continue;
            }
            let start = usize::from(field.ecs_offset);
            let end = start.checked_add(8).ok_or_else(|| {
                ReferenceTableError::InvalidSchema(format!(
                    "RID field {:?} offset overflows",
                    field.name
                ))
            })?;
            let bytes = payload.fixed.get(start..end).ok_or_else(|| {
                ReferenceTableError::InvalidSchema(format!(
                    "RID field {:?} lies outside its fixed blob",
                    field.name
                ))
            })?;
            let target = ReferenceId::new(u64::from_le_bytes(bytes.try_into().map_err(|_| {
                ReferenceTableError::InvalidSchema("RID slot is not eight bytes".to_owned())
            })?))?;
            let (contract_id, _) = self.contract_for(
                owner_kind,
                canonical_owner_type_id,
                &field.name,
                ReferenceFieldRole::Fixed,
            )?;
            links.push(ReferenceLink {
                slot: ReferenceEdgeSlot::Fixed {
                    field: field.name.clone(),
                    offset: field.ecs_offset,
                },
                storage: ReferenceEdgeStorage::Direct,
                target,
                contract_id,
                byte_offset: start,
            });
        }

        for field in &layout.dynamic_fields {
            if field.kind == DynamicFieldKind::Dictionary
                && (field.key_tag == FIELD_TAG_REFERENCE_RID
                    || (field.key_tag == DYNAMIC_TAG_AGGREGATE
                        && field
                            .key_layout
                            .iter()
                            .any(|leaf| leaf.tag == FIELD_TAG_REFERENCE_RID)))
            {
                return Err(ReferenceTableError::InvalidSchema(format!(
                    "{owner_kind:?} type {owner_type_id:#018x} field {:?} contains a RID dictionary key",
                    field.name
                )));
            }
            let Some(bytes) = payload.dynamic.get(&field.name) else {
                if require_all_dynamic {
                    return Err(ReferenceTableError::MissingDynamicField {
                        owner_kind,
                        owner_type_id,
                        field_name: field.name.clone(),
                    });
                }
                continue;
            };
            if !validate_dynamic_field_payload(bytes, field) {
                return Err(ReferenceTableError::InvalidDynamicPayload {
                    owner_kind,
                    owner_type_id,
                    field_name: field.name.clone(),
                });
            }
            extract_dynamic_links(
                self,
                owner_kind,
                canonical_owner_type_id,
                field,
                bytes,
                &mut links,
            )?;
        }

        Ok(links)
    }

    fn canonical_owner_type_id(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
    ) -> Result<u64, ReferenceTableError> {
        self.owner_layout(owner_kind, owner_type_id)
            .map(|layout| layout.type_id)
            .ok_or(ReferenceTableError::UnknownSerializedType {
                owner_kind,
                owner_type_id,
            })
    }

    fn apply_detached_patches(
        &self,
        source: ReferenceMutationSource,
        current: &ReferencePayload,
        patches: &[ReferenceMutationPatch],
        mut remap: impl FnMut(u64) -> Result<ReferenceId, ReferenceTableError>,
    ) -> Result<ReferencePayload, ReferenceTableError> {
        validate_mutation_patch_order(patches)?;
        let layout = self
            .owner_layout(source.owner_kind, source.owner_type_id)
            .ok_or(ReferenceTableError::UnknownSerializedType {
                owner_kind: source.owner_kind,
                owner_type_id: source.owner_type_id,
            })?;
        self.validate_owner_payload(source.owner_kind, source.owner_type_id, current)?;
        let mut next = current.clone();

        for patch in patches {
            if let Some(field) = layout
                .fields
                .iter()
                .find(|field| field.name == patch.field_name)
            {
                let width = fixed_field_wire_size(field.type_tag).ok_or_else(|| {
                    ReferenceTableError::InvalidSchema(format!(
                        "{owner_kind:?} type {owner_type_id:#018x} field {field_name:?} has unsupported fixed tag {tag}",
                        owner_kind = source.owner_kind,
                        owner_type_id = source.owner_type_id,
                        field_name = patch.field_name,
                        tag = field.type_tag,
                    ))
                })?;
                if patch.expected.len() != width || patch.replacement.len() != width {
                    return Err(ReferenceTableError::MutationPatchSize {
                        field_name: patch.field_name.clone(),
                        expected: width,
                        previous: patch.expected.len(),
                        replacement: patch.replacement.len(),
                    });
                }
                let start = usize::from(field.ecs_offset);
                let end = start
                    .checked_add(width)
                    .ok_or(ReferenceTableError::MalformedReferencePayload)?;
                let previous = current.fixed.get(start..end).ok_or_else(|| {
                    ReferenceTableError::InvalidSchema(format!(
                        "fixed field {:?} lies outside its owner payload",
                        field.name
                    ))
                })?;
                if previous != patch.expected {
                    return Err(ReferenceTableError::MutationPatchStale {
                        field_name: patch.field_name.clone(),
                    });
                }
                let mut replacement = patch.replacement.clone();
                if field.type_tag == FIELD_TAG_REFERENCE_RID {
                    remap_rid_at(&mut replacement, 0, &mut remap)?;
                }
                next.fixed[start..end].copy_from_slice(&replacement);
                continue;
            }

            if let Some(field) = layout
                .dynamic_fields
                .iter()
                .find(|field| field.name == patch.field_name)
            {
                let previous = current.dynamic.get(&field.name).ok_or_else(|| {
                    ReferenceTableError::MissingDynamicField {
                        owner_kind: source.owner_kind,
                        owner_type_id: source.owner_type_id,
                        field_name: field.name.clone(),
                    }
                })?;
                if previous != &patch.expected {
                    return Err(ReferenceTableError::MutationPatchStale {
                        field_name: patch.field_name.clone(),
                    });
                }
                let mut replacement = patch.replacement.clone();
                let offsets = detached_dynamic_rid_offsets(
                    source.owner_kind,
                    layout.type_id,
                    field,
                    &replacement,
                )?;
                for offset in offsets {
                    remap_rid_at(&mut replacement, offset, &mut remap)?;
                }
                canonicalize_remapped_set(field, &mut replacement)?;
                next.dynamic.insert(field.name.clone(), replacement);
                continue;
            }

            return Err(ReferenceTableError::UnknownMutationField {
                owner_kind: source.owner_kind,
                owner_type_id: source.owner_type_id,
                field_name: patch.field_name.clone(),
            });
        }

        self.validate_owner_payload(source.owner_kind, source.owner_type_id, &next)?;
        Ok(next)
    }

    fn restore_patches(
        &self,
        source: ReferenceMutationSource,
        current: &ReferencePayload,
        patches: &[ReferenceMutationPatch],
        mut remap: impl FnMut(u64) -> Result<ReferenceId, ReferenceTableError>,
    ) -> Result<ReferencePayload, ReferenceTableError> {
        validate_mutation_patch_order(patches)?;
        let layout = self
            .owner_layout(source.owner_kind, source.owner_type_id)
            .ok_or(ReferenceTableError::UnknownSerializedType {
                owner_kind: source.owner_kind,
                owner_type_id: source.owner_type_id,
            })?;
        self.validate_owner_payload(source.owner_kind, source.owner_type_id, current)?;
        let mut restored = current.clone();

        for patch in patches {
            if let Some(field) = layout
                .fields
                .iter()
                .find(|field| field.name == patch.field_name)
            {
                let width = fixed_field_wire_size(field.type_tag).ok_or_else(|| {
                    ReferenceTableError::InvalidSchema(format!(
                        "unsupported fixed tag {} for field {:?}",
                        field.type_tag, field.name
                    ))
                })?;
                if patch.expected.len() != width || patch.replacement.len() != width {
                    return Err(ReferenceTableError::MutationPatchSize {
                        field_name: patch.field_name.clone(),
                        expected: width,
                        previous: patch.expected.len(),
                        replacement: patch.replacement.len(),
                    });
                }
                let start = usize::from(field.ecs_offset);
                let end = start
                    .checked_add(width)
                    .ok_or(ReferenceTableError::MalformedReferencePayload)?;
                let current_bytes = current.fixed.get(start..end).ok_or_else(|| {
                    ReferenceTableError::InvalidSchema(format!(
                        "fixed field {:?} lies outside its owner payload",
                        field.name
                    ))
                })?;
                let mut committed = patch.replacement.clone();
                if field.type_tag == FIELD_TAG_REFERENCE_RID {
                    remap_rid_at(&mut committed, 0, &mut remap)?;
                }
                if current_bytes != committed {
                    return Err(ReferenceTableError::MutationPatchChanged {
                        field_name: patch.field_name.clone(),
                    });
                }
                restored.fixed[start..end].copy_from_slice(&patch.expected);
                continue;
            }

            if let Some(field) = layout
                .dynamic_fields
                .iter()
                .find(|field| field.name == patch.field_name)
            {
                let current_bytes = current.dynamic.get(&field.name).ok_or_else(|| {
                    ReferenceTableError::MissingDynamicField {
                        owner_kind: source.owner_kind,
                        owner_type_id: source.owner_type_id,
                        field_name: field.name.clone(),
                    }
                })?;
                let mut committed = patch.replacement.clone();
                let offsets = detached_dynamic_rid_offsets(
                    source.owner_kind,
                    layout.type_id,
                    field,
                    &committed,
                )?;
                for offset in offsets {
                    remap_rid_at(&mut committed, offset, &mut remap)?;
                }
                canonicalize_remapped_set(field, &mut committed)?;
                if current_bytes != &committed {
                    return Err(ReferenceTableError::MutationPatchChanged {
                        field_name: patch.field_name.clone(),
                    });
                }
                restored
                    .dynamic
                    .insert(field.name.clone(), patch.expected.clone());
                continue;
            }

            return Err(ReferenceTableError::UnknownMutationField {
                owner_kind: source.owner_kind,
                owner_type_id: source.owner_type_id,
                field_name: patch.field_name.clone(),
            });
        }

        self.validate_owner_payload(source.owner_kind, source.owner_type_id, &restored)?;
        Ok(restored)
    }

    fn ensure_valid(&self) -> Result<(), ReferenceTableError> {
        match &self.build_error {
            Some(error) => Err(ReferenceTableError::InvalidSchema(error.clone())),
            None => Ok(()),
        }
    }
}

fn validate_reference_schema_graph(
    resource: &FieldMapResource,
    schema: &ReferenceSchema,
) -> Result<(), String> {
    let reference_types = resource
        .reference_types()
        .map(|entry| (entry.field_blob.type_id, entry))
        .collect::<BTreeMap<_, _>>();
    let canonical_ids = reference_types.keys().copied().collect::<BTreeSet<_>>();
    let mut concrete_types = BTreeSet::new();
    let mut full_names = BTreeSet::new();
    let mut aliases = HashMap::new();
    for (type_id, entry) in &reference_types {
        if *type_id == 0 {
            return Err("reference schema contains reserved concrete type ID zero".to_owned());
        }
        if entry.full_name.is_empty() || !full_names.insert(entry.full_name.as_str()) {
            return Err(format!(
                "reference schema repeats or omits the full name for concrete type {type_id:#018x}"
            ));
        }
        let layout_id = schema
            .reference_layout_id(*type_id)
            .ok_or_else(|| format!("reference type {type_id:#018x} has no canonical layout"))?;
        if layout_id.get() == 0 {
            return Err(format!(
                "reference type {type_id:#018x} has reserved layout ID zero"
            ));
        }
        concrete_types.insert((entry.full_name.clone(), *type_id));
        for alias in &entry.field_blob.type_aliases {
            if *alias == 0 || canonical_ids.contains(alias) {
                return Err(format!(
                    "reference type {type_id:#018x} has invalid alias {alias:#018x}"
                ));
            }
            if aliases.insert(*alias, *type_id).is_some() {
                return Err(format!(
                    "reference alias {alias:#018x} appears more than once"
                ));
            }
        }
    }

    let contracts = resource.reference_contracts().collect::<Vec<_>>();
    let mut contract_names = BTreeSet::new();
    let mut implementer_union = BTreeSet::new();
    for (contract_id, contract) in contracts.iter().enumerate() {
        if contract.declared_type.is_empty()
            || !contract_names.insert(contract.declared_type.as_str())
        {
            return Err(format!(
                "reference contract {contract_id} repeats or omits its declared type"
            ));
        }
        let mut contract_implementers = BTreeSet::new();
        for implementer in &contract.implementers {
            let entry = reference_types.get(&implementer.type_id).ok_or_else(|| {
                format!(
                    "reference contract {contract_id} names absent concrete type {:#018x}",
                    implementer.type_id
                )
            })?;
            if entry.full_name != implementer.full_name {
                return Err(format!(
                    "reference contract {contract_id} names concrete type {:#018x} as {:?}, expected {:?}",
                    implementer.type_id, implementer.full_name, entry.full_name
                ));
            }
            let identity = (implementer.full_name.clone(), implementer.type_id);
            if !contract_implementers.insert(identity.clone()) {
                return Err(format!(
                    "reference contract {contract_id} repeats concrete type {:#018x}",
                    implementer.type_id
                ));
            }
            implementer_union.insert(identity);
        }
    }
    if implementer_union != concrete_types {
        return Err(
            "reference types must exactly match the union of contract implementers".to_owned(),
        );
    }

    let mut expected_binding_keys = HashSet::new();
    for owner in resource.script_types() {
        collect_expected_reference_bindings(
            SerializedTypeOwnerKind::Script,
            owner.type_id,
            owner,
            &mut expected_binding_keys,
        )?;
    }
    for (owner_type_id, owner) in &reference_types {
        collect_expected_reference_bindings(
            SerializedTypeOwnerKind::Reference,
            *owner_type_id,
            &owner.field_blob,
            &mut expected_binding_keys,
        )?;
    }

    let mut used_contracts = BTreeSet::new();
    let mut binding_keys = HashSet::new();
    for binding in resource.reference_bindings() {
        let contract_id = usize::from(binding.contract_id.0);
        if contract_id >= contracts.len() {
            return Err(format!(
                "reference binding for field {:?} names absent contract {contract_id}",
                binding.field_name
            ));
        }
        used_contracts.insert(contract_id);
        let key = ReferenceBindingKey {
            owner_kind: binding.owner_kind,
            owner_type_id: binding.owner_type_id,
            field_name: binding.field_name.clone(),
            role: binding.role.clone(),
        };
        if !binding_keys.insert(key.clone()) {
            return Err(format!(
                "reference schema repeats a binding for {:?} type {:#018x} field {:?}",
                binding.owner_kind, binding.owner_type_id, binding.field_name
            ));
        }
        let owner_is_canonical = match binding.owner_kind {
            SerializedTypeOwnerKind::Script => resource
                .script_types()
                .any(|entry| entry.type_id == binding.owner_type_id),
            SerializedTypeOwnerKind::Reference => canonical_ids.contains(&binding.owner_type_id),
        };
        let owner_layout = owner_is_canonical
            .then(|| schema.owner_layout(binding.owner_kind, binding.owner_type_id))
            .flatten()
            .ok_or_else(|| {
                format!(
                    "reference binding names absent canonical {:?} owner {:#018x}",
                    binding.owner_kind, binding.owner_type_id
                )
            })?;
        if !reference_binding_matches_layout(owner_layout, &key) {
            return Err(format!(
                "reference binding for {:?} type {:#018x} field {:?} does not match a RID-bearing field role",
                binding.owner_kind, binding.owner_type_id, binding.field_name
            ));
        }
    }
    if binding_keys != expected_binding_keys {
        return Err(
            "reference bindings must exactly match every RID-bearing field role".to_owned(),
        );
    }
    if used_contracts.len() != contracts.len()
        || (0..contracts.len()).any(|contract_id| !used_contracts.contains(&contract_id))
    {
        return Err("reference schema contains an unused contract".to_owned());
    }
    Ok(())
}

fn collect_expected_reference_bindings(
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    layout: &FieldBlobEntry,
    bindings: &mut HashSet<ReferenceBindingKey>,
) -> Result<(), String> {
    for field in &layout.fields {
        if field.type_tag == FIELD_TAG_REFERENCE_RID {
            insert_expected_reference_binding(
                bindings,
                ReferenceBindingKey {
                    owner_kind,
                    owner_type_id,
                    field_name: field.name.clone(),
                    role: ReferenceFieldRole::Fixed,
                },
            )?;
        }
    }

    for field in &layout.dynamic_fields {
        if field.kind == DynamicFieldKind::Dictionary
            && (field.key_tag == FIELD_TAG_REFERENCE_RID
                || (field.key_tag == DYNAMIC_TAG_AGGREGATE
                    && field
                        .key_layout
                        .iter()
                        .any(|leaf| leaf.tag == FIELD_TAG_REFERENCE_RID)))
        {
            return Err(format!(
                "{owner_kind:?} type {owner_type_id:#018x} field {:?} contains a RID dictionary key",
                field.name
            ));
        }

        let (role, tag, aggregate) = match field.kind {
            DynamicFieldKind::Scalar | DynamicFieldKind::Dictionary => (
                DynamicReferenceRole::Value,
                field.value_tag,
                field.value_layout.as_slice(),
            ),
            DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => (
                DynamicReferenceRole::Element,
                field.element_tag,
                field.element_layout.as_slice(),
            ),
        };
        if tag == FIELD_TAG_REFERENCE_RID {
            insert_expected_reference_binding(
                bindings,
                ReferenceBindingKey {
                    owner_kind,
                    owner_type_id,
                    field_name: field.name.clone(),
                    role: ReferenceFieldRole::Dynamic {
                        role,
                        aggregate_path: None,
                    },
                },
            )?;
        } else if tag == DYNAMIC_TAG_AGGREGATE {
            for leaf in aggregate
                .iter()
                .filter(|leaf| leaf.tag == FIELD_TAG_REFERENCE_RID)
            {
                insert_expected_reference_binding(
                    bindings,
                    ReferenceBindingKey {
                        owner_kind,
                        owner_type_id,
                        field_name: field.name.clone(),
                        role: ReferenceFieldRole::Dynamic {
                            role,
                            aggregate_path: Some(leaf.path.clone()),
                        },
                    },
                )?;
            }
        }
    }
    Ok(())
}

fn insert_expected_reference_binding(
    bindings: &mut HashSet<ReferenceBindingKey>,
    key: ReferenceBindingKey,
) -> Result<(), String> {
    if bindings.insert(key.clone()) {
        return Ok(());
    }
    Err(format!(
        "reference schema repeats a RID-bearing role for {:?} type {:#018x} field {:?}",
        key.owner_kind, key.owner_type_id, key.field_name
    ))
}

fn reference_binding_matches_layout(layout: &FieldBlobEntry, key: &ReferenceBindingKey) -> bool {
    match &key.role {
        ReferenceFieldRole::Fixed => layout
            .fields
            .iter()
            .any(|field| field.name == key.field_name && field.type_tag == FIELD_TAG_REFERENCE_RID),
        ReferenceFieldRole::Dynamic {
            role,
            aggregate_path,
        } => {
            let Some(field) = layout
                .dynamic_fields
                .iter()
                .find(|field| field.name == key.field_name)
            else {
                return false;
            };
            let (tag, aggregate) = match (field.kind, role) {
                (
                    DynamicFieldKind::Scalar | DynamicFieldKind::Dictionary,
                    DynamicReferenceRole::Value,
                ) => (field.value_tag, field.value_layout.as_slice()),
                (
                    DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set,
                    DynamicReferenceRole::Element,
                ) => (field.element_tag, field.element_layout.as_slice()),
                _ => return false,
            };
            match aggregate_path {
                None => tag == FIELD_TAG_REFERENCE_RID,
                Some(path) => {
                    tag == DYNAMIC_TAG_AGGREGATE
                        && aggregate
                            .iter()
                            .any(|leaf| leaf.path == *path && leaf.tag == FIELD_TAG_REFERENCE_RID)
                }
            }
        }
    }
}

fn reference_contract_signature(
    contract: &ReferenceRoleContract,
) -> Result<Vec<u8>, ReferenceTableError> {
    let mut bytes = Vec::new();
    push_network_string(&mut bytes, &contract.declared_type)?;
    push_network_len(&mut bytes, contract.implementations.len())?;
    for implementation in contract.implementations.values() {
        bytes.extend_from_slice(&implementation.concrete_type_id.to_le_bytes());
        bytes.extend_from_slice(&implementation.layout_id.get().to_le_bytes());
    }
    Ok(bytes)
}

fn reference_binding_sort_key(key: &ReferenceBindingKey) -> (u8, u64, &str, u8, bool, &str) {
    let owner_kind = match key.owner_kind {
        SerializedTypeOwnerKind::Script => 0,
        SerializedTypeOwnerKind::Reference => 1,
    };
    let (role, aggregate_path) = match &key.role {
        ReferenceFieldRole::Fixed => (0, None),
        ReferenceFieldRole::Dynamic {
            role: DynamicReferenceRole::Element,
            aggregate_path,
        } => (1, aggregate_path.as_deref()),
        ReferenceFieldRole::Dynamic {
            role: DynamicReferenceRole::Value,
            aggregate_path,
        } => (2, aggregate_path.as_deref()),
    };
    (
        owner_kind,
        key.owner_type_id,
        &key.field_name,
        role,
        aggregate_path.is_some(),
        aggregate_path.unwrap_or(""),
    )
}

fn push_reference_binding_key(
    out: &mut Vec<u8>,
    key: &ReferenceBindingKey,
) -> Result<(), ReferenceTableError> {
    let (owner_kind, owner_type_id, field_name, role, has_aggregate_path, aggregate_path) =
        reference_binding_sort_key(key);
    out.push(owner_kind);
    out.extend_from_slice(&owner_type_id.to_le_bytes());
    push_network_string(out, field_name)?;
    out.push(role);
    out.push(u8::from(has_aggregate_path));
    if has_aggregate_path {
        push_network_string(out, aggregate_path)?;
    }
    Ok(())
}

fn push_network_len(out: &mut Vec<u8>, len: usize) -> Result<(), ReferenceTableError> {
    let len = u32::try_from(len).map_err(|_| {
        ReferenceTableError::InvalidSchema("reference schema exceeds u32 length".to_owned())
    })?;
    out.extend_from_slice(&len.to_le_bytes());
    Ok(())
}

fn push_network_bytes(out: &mut Vec<u8>, value: &[u8]) -> Result<(), ReferenceTableError> {
    push_network_len(out, value.len())?;
    out.extend_from_slice(value);
    Ok(())
}

fn push_network_string(out: &mut Vec<u8>, value: &str) -> Result<(), ReferenceTableError> {
    push_network_bytes(out, value.as_bytes())
}

fn record_layout_signature(
    signatures: &mut HashMap<u64, Vec<u8>>,
    layout_id: ReferenceLayoutId,
    signature: Vec<u8>,
    full_name: &str,
) -> Result<(), String> {
    if layout_id.get() == 0 {
        return Err(format!(
            "reference type {full_name:?} produced reserved zero layout fingerprint"
        ));
    }
    if let Some(previous) = signatures.get(&layout_id.get()) {
        if previous != &signature {
            return Err(format!(
                "distinct canonical reference layouts collide at fingerprint {:#018x}",
                layout_id.get()
            ));
        }
    } else {
        signatures.insert(layout_id.get(), signature);
    }
    Ok(())
}

pub(crate) fn reference_layout_fingerprint(
    resource: &FieldMapResource,
    reference_type: &crate::field_map::ReferenceTypeEntry,
) -> Result<(ReferenceLayoutId, Vec<u8>), String> {
    let owner_type_id = reference_type.field_blob.type_id;
    let blob = &reference_type.field_blob;
    let mut bytes = Vec::new();
    push_string(&mut bytes, "acacia-reference-layout-v1");
    bytes.extend_from_slice(&blob.blob_size.to_le_bytes());
    bytes.extend_from_slice(&blob.blob_alignment.to_le_bytes());

    let mut fixed_fields = blob.fields.iter().collect::<Vec<_>>();
    fixed_fields.sort_by(|left, right| {
        (left.ecs_offset, left.name.as_str(), left.type_tag).cmp(&(
            right.ecs_offset,
            right.name.as_str(),
            right.type_tag,
        ))
    });
    push_len(&mut bytes, fixed_fields.len())?;
    for field in fixed_fields {
        push_string(&mut bytes, &field.name);
        bytes.push(field.type_tag);
        bytes.extend_from_slice(&field.ecs_offset.to_le_bytes());
        if field.type_tag == FIELD_TAG_REFERENCE_RID {
            push_contract_identity(
                &mut bytes,
                resource,
                owner_type_id,
                &field.name,
                ReferenceFieldRole::Fixed,
            )?;
        }
    }

    let mut dynamic_fields = blob.dynamic_fields.iter().collect::<Vec<_>>();
    dynamic_fields.sort_by(|left, right| left.name.cmp(&right.name));
    push_len(&mut bytes, dynamic_fields.len())?;
    for field in dynamic_fields {
        push_dynamic_layout(&mut bytes, resource, owner_type_id, field)?;
    }

    Ok((
        ReferenceLayoutId(xxhash_rust::xxh64::xxh64(&bytes, 0)),
        bytes,
    ))
}

pub(crate) fn script_packet_layout_fingerprint(
    blob: &FieldBlobEntry,
) -> Result<(u64, Vec<u8>), String> {
    script_packet_layout_signature(blob)
}

fn script_packet_layout_signature(blob: &FieldBlobEntry) -> Result<(u64, Vec<u8>), String> {
    let mut bytes = Vec::new();
    push_string(&mut bytes, "acacia-script-packet-layout-v1");
    bytes.push(0);
    bytes.extend_from_slice(&blob.blob_size.to_le_bytes());
    bytes.extend_from_slice(&blob.blob_alignment.to_le_bytes());

    let mut fixed_fields = blob.fields.iter().collect::<Vec<_>>();
    fixed_fields.sort_by(|left, right| {
        left.ecs_offset
            .cmp(&right.ecs_offset)
            .then_with(|| utf16_ordinal_cmp(&left.name, &right.name))
            .then_with(|| left.type_tag.cmp(&right.type_tag))
    });
    push_len(&mut bytes, fixed_fields.len())?;
    for field in fixed_fields {
        push_string(&mut bytes, &field.name);
        bytes.push(field.type_tag);
        bytes.extend_from_slice(&field.ecs_offset.to_le_bytes());
        let field_size = element_fixed_size(field.type_tag).ok_or_else(|| {
            format!(
                "script type {:#018x} field {:?} has unsupported fixed tag {}",
                blob.type_id, field.name, field.type_tag
            )
        })?;
        bytes.extend_from_slice(
            &u32::try_from(field_size)
                .map_err(|_| "fixed field size exceeds u32".to_owned())?
                .to_le_bytes(),
        );
        if field.type_tag == FIELD_TAG_REFERENCE_RID {
            push_packet_role(&mut bytes, 0, None);
        }
    }

    let mut dynamic_fields = blob.dynamic_fields.iter().collect::<Vec<_>>();
    dynamic_fields.sort_by(|left, right| utf16_ordinal_cmp(&left.name, &right.name));
    push_len(&mut bytes, dynamic_fields.len())?;
    for field in dynamic_fields {
        push_packet_dynamic_layout(&mut bytes, field)?;
    }

    let layout_id = xxhash_rust::xxh64::xxh64(&bytes, 0);
    if layout_id == 0 {
        return Err(format!(
            "script type {:#018x} produced reserved zero packet layout ID",
            blob.type_id
        ));
    }
    Ok((layout_id, bytes))
}

fn push_dynamic_layout(
    out: &mut Vec<u8>,
    resource: &FieldMapResource,
    owner_type_id: u64,
    field: &DynamicFieldEntry,
) -> Result<(), String> {
    push_string(out, &field.name);
    out.push(field.kind as u8);
    out.extend_from_slice(&[field.element_tag, field.key_tag, field.value_tag]);
    push_aggregate_layout(out, &field.element_layout)?;
    push_aggregate_layout(out, &field.key_layout)?;
    push_aggregate_layout(out, &field.value_layout)?;

    match field.kind {
        DynamicFieldKind::Scalar => push_role_contracts(
            out,
            resource,
            owner_type_id,
            field,
            DynamicReferenceRole::Value,
            field.value_tag,
            &field.value_layout,
        ),
        DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => {
            push_role_contracts(
                out,
                resource,
                owner_type_id,
                field,
                DynamicReferenceRole::Element,
                field.element_tag,
                &field.element_layout,
            )
        }
        DynamicFieldKind::Dictionary => {
            if field.key_tag == FIELD_TAG_REFERENCE_RID
                || (field.key_tag == DYNAMIC_TAG_AGGREGATE
                    && field
                        .key_layout
                        .iter()
                        .any(|leaf| leaf.tag == FIELD_TAG_REFERENCE_RID))
            {
                return Err(format!(
                    "reference type {owner_type_id:#018x} field {:?} contains a RID dictionary key",
                    field.name
                ));
            }
            push_role_contracts(
                out,
                resource,
                owner_type_id,
                field,
                DynamicReferenceRole::Value,
                field.value_tag,
                &field.value_layout,
            )
        }
    }
}

fn push_aggregate_layout(
    out: &mut Vec<u8>,
    layout: &[crate::field_map::AggregateLeaf],
) -> Result<(), String> {
    push_len(out, layout.len())?;
    for leaf in layout {
        push_string(out, &leaf.path);
        out.push(leaf.tag);
    }
    Ok(())
}

fn push_role_contracts(
    out: &mut Vec<u8>,
    resource: &FieldMapResource,
    owner_type_id: u64,
    field: &DynamicFieldEntry,
    role: DynamicReferenceRole,
    tag: u8,
    layout: &[crate::field_map::AggregateLeaf],
) -> Result<(), String> {
    if tag == FIELD_TAG_REFERENCE_RID {
        push_contract_identity(
            out,
            resource,
            owner_type_id,
            &field.name,
            ReferenceFieldRole::Dynamic {
                role,
                aggregate_path: None,
            },
        )?;
    } else if tag == DYNAMIC_TAG_AGGREGATE {
        for leaf in layout
            .iter()
            .filter(|leaf| leaf.tag == FIELD_TAG_REFERENCE_RID)
        {
            push_contract_identity(
                out,
                resource,
                owner_type_id,
                &field.name,
                ReferenceFieldRole::Dynamic {
                    role,
                    aggregate_path: Some(leaf.path.clone()),
                },
            )?;
        }
    }
    Ok(())
}

fn push_contract_identity(
    out: &mut Vec<u8>,
    resource: &FieldMapResource,
    owner_type_id: u64,
    field_name: &str,
    role: ReferenceFieldRole,
) -> Result<(), String> {
    let binding = resource
        .reference_bindings()
        .iter()
        .find(|binding| {
            binding.owner_kind == SerializedTypeOwnerKind::Reference
                && binding.owner_type_id == owner_type_id
                && binding.field_name == field_name
                && binding.role == role
        })
        .ok_or_else(|| {
            format!(
                "reference type {owner_type_id:#018x} field {field_name:?} is missing its RID contract binding"
            )
        })?;
    let contract = resource
        .reference_contract_by_id(binding.contract_id)
        .ok_or_else(|| {
            format!(
                "reference type {owner_type_id:#018x} field {field_name:?} binds absent contract {}",
                binding.contract_id.0
            )
        })?;
    push_string(out, &contract.declared_type);
    Ok(())
}

fn push_packet_dynamic_layout(out: &mut Vec<u8>, field: &DynamicFieldEntry) -> Result<(), String> {
    push_string(out, &field.name);
    out.push(field.kind as u8);
    out.extend_from_slice(&[field.element_tag, field.key_tag, field.value_tag]);
    push_packet_aggregate_layout(out, &field.element_layout)?;
    push_packet_aggregate_layout(out, &field.key_layout)?;
    push_packet_aggregate_layout(out, &field.value_layout)?;

    match field.kind {
        DynamicFieldKind::Scalar => {
            push_packet_role_layout(out, 2, field.value_tag, &field.value_layout)
        }
        DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => {
            push_packet_role_layout(out, 1, field.element_tag, &field.element_layout)
        }
        DynamicFieldKind::Dictionary => {
            if field.key_tag == FIELD_TAG_REFERENCE_RID
                || (field.key_tag == DYNAMIC_TAG_AGGREGATE
                    && field
                        .key_layout
                        .iter()
                        .any(|leaf| leaf.tag == FIELD_TAG_REFERENCE_RID))
            {
                return Err(format!(
                    "script packet field {:?} contains a RID dictionary key",
                    field.name
                ));
            }
            push_packet_role_layout(out, 2, field.value_tag, &field.value_layout)
        }
    }
}

fn push_packet_aggregate_layout(
    out: &mut Vec<u8>,
    layout: &[crate::field_map::AggregateLeaf],
) -> Result<(), String> {
    let mut leaves = layout.iter().collect::<Vec<_>>();
    leaves.sort_by(|left, right| {
        utf16_ordinal_cmp(&left.path, &right.path).then_with(|| left.tag.cmp(&right.tag))
    });
    push_len(out, leaves.len())?;
    for leaf in leaves {
        push_string(out, &leaf.path);
        out.push(leaf.tag);
    }
    Ok(())
}

fn push_packet_role_layout(
    out: &mut Vec<u8>,
    role: u8,
    tag: u8,
    layout: &[crate::field_map::AggregateLeaf],
) -> Result<(), String> {
    if tag == FIELD_TAG_REFERENCE_RID {
        push_packet_role(out, role, None);
    } else if tag == DYNAMIC_TAG_AGGREGATE {
        let mut leaves = layout
            .iter()
            .filter(|leaf| leaf.tag == FIELD_TAG_REFERENCE_RID)
            .collect::<Vec<_>>();
        leaves.sort_by(|left, right| utf16_ordinal_cmp(&left.path, &right.path));
        for leaf in leaves {
            push_packet_role(out, role, Some(&leaf.path));
        }
    }
    Ok(())
}

fn push_packet_role(out: &mut Vec<u8>, role: u8, aggregate_path: Option<&str>) {
    out.push(role);
    push_string(out, aggregate_path.unwrap_or(""));
}

fn push_len(out: &mut Vec<u8>, len: usize) -> Result<(), String> {
    let len = u32::try_from(len).map_err(|_| "reference layout exceeds u32 length".to_owned())?;
    out.extend_from_slice(&len.to_le_bytes());
    Ok(())
}

fn push_string(out: &mut Vec<u8>, value: &str) {
    let len = u32::try_from(value.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(value.as_bytes());
}

fn extract_dynamic_links(
    schema: &ReferenceSchema,
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    field: &DynamicFieldEntry,
    bytes: &[u8],
    links: &mut Vec<ReferenceLink>,
) -> Result<(), ReferenceTableError> {
    let mut cursor = ReferenceByteCursor::new(bytes);
    match field.kind {
        DynamicFieldKind::Scalar => parse_dynamic_role(
            &mut cursor,
            schema,
            owner_kind,
            owner_type_id,
            field,
            DynamicReferenceRole::Value,
            ReferenceEdgeStorage::Direct,
            None,
            field.value_tag,
            &field.value_layout,
            true,
            links,
        )?,
        DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => {
            let storage = match field.kind {
                DynamicFieldKind::Array => ReferenceEdgeStorage::Array,
                DynamicFieldKind::List => ReferenceEdgeStorage::List,
                DynamicFieldKind::Set => ReferenceEdgeStorage::Set,
                _ => unreachable!(),
            };
            if let Some(count) = cursor.read_collection_count()? {
                for index in 0..count {
                    parse_dynamic_role(
                        &mut cursor,
                        schema,
                        owner_kind,
                        owner_type_id,
                        field,
                        DynamicReferenceRole::Element,
                        storage,
                        Some(index),
                        field.element_tag,
                        &field.element_layout,
                        true,
                        links,
                    )?;
                }
            }
        }
        DynamicFieldKind::Dictionary => {
            if let Some(count) = cursor.read_collection_count()? {
                for index in 0..count {
                    parse_dynamic_role(
                        &mut cursor,
                        schema,
                        owner_kind,
                        owner_type_id,
                        field,
                        DynamicReferenceRole::Element,
                        ReferenceEdgeStorage::DictionaryValue,
                        Some(index),
                        field.key_tag,
                        &field.key_layout,
                        false,
                        links,
                    )?;
                    parse_dynamic_role(
                        &mut cursor,
                        schema,
                        owner_kind,
                        owner_type_id,
                        field,
                        DynamicReferenceRole::Value,
                        ReferenceEdgeStorage::DictionaryValue,
                        Some(index),
                        field.value_tag,
                        &field.value_layout,
                        true,
                        links,
                    )?;
                }
            }
        }
    }
    if cursor.at_end() {
        Ok(())
    } else {
        Err(ReferenceTableError::InvalidDynamicPayload {
            owner_kind,
            owner_type_id,
            field_name: field.name.clone(),
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn parse_dynamic_role(
    cursor: &mut ReferenceByteCursor<'_>,
    schema: &ReferenceSchema,
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    field: &DynamicFieldEntry,
    role: DynamicReferenceRole,
    storage: ReferenceEdgeStorage,
    index: Option<u32>,
    tag: u8,
    layout: &[AggregateLeaf],
    allow_references: bool,
    links: &mut Vec<ReferenceLink>,
) -> Result<(), ReferenceTableError> {
    if tag != DYNAMIC_TAG_AGGREGATE {
        return parse_dynamic_scalar(
            cursor,
            schema,
            owner_kind,
            owner_type_id,
            field,
            role,
            storage,
            index,
            None,
            tag,
            allow_references,
            links,
        );
    }

    let body_len = cursor.read_nonnegative_i32()?;
    let body_end = cursor
        .position()
        .checked_add(body_len)
        .ok_or_else(|| invalid_dynamic(owner_kind, owner_type_id, field))?;
    if body_end > cursor.len() {
        return Err(invalid_dynamic(owner_kind, owner_type_id, field));
    }
    for leaf in layout {
        parse_dynamic_scalar(
            cursor,
            schema,
            owner_kind,
            owner_type_id,
            field,
            role,
            storage,
            index,
            Some(&leaf.path),
            leaf.tag,
            allow_references,
            links,
        )?;
    }
    if cursor.position() != body_end {
        return Err(invalid_dynamic(owner_kind, owner_type_id, field));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn parse_dynamic_scalar(
    cursor: &mut ReferenceByteCursor<'_>,
    schema: &ReferenceSchema,
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    field: &DynamicFieldEntry,
    role: DynamicReferenceRole,
    storage: ReferenceEdgeStorage,
    index: Option<u32>,
    aggregate_path: Option<&str>,
    tag: u8,
    allow_references: bool,
    links: &mut Vec<ReferenceLink>,
) -> Result<(), ReferenceTableError> {
    if tag == FIELD_TAG_REFERENCE_RID {
        if !allow_references {
            return Err(ReferenceTableError::InvalidSchema(format!(
                "{owner_kind:?} type {owner_type_id:#018x} field {:?} contains a RID dictionary key",
                field.name
            )));
        }
        let byte_offset = cursor.position();
        let target = ReferenceId::new(cursor.read_u64()?)?;
        let binding_role = ReferenceFieldRole::Dynamic {
            role,
            aggregate_path: aggregate_path.map(str::to_owned),
        };
        let (contract_id, _) =
            schema.contract_for(owner_kind, owner_type_id, &field.name, binding_role)?;
        links.push(ReferenceLink {
            slot: ReferenceEdgeSlot::Dynamic {
                field: field.name.clone(),
                index,
                aggregate_path: aggregate_path.map(str::to_owned),
            },
            storage,
            target,
            contract_id,
            byte_offset,
        });
        return Ok(());
    }

    let fixed_size = match tag {
        DYNAMIC_TAG_F32 | DYNAMIC_TAG_I32 | DYNAMIC_TAG_U32 => 4,
        DYNAMIC_TAG_BOOL | DYNAMIC_TAG_U8 | DYNAMIC_TAG_I8 => 1,
        DYNAMIC_TAG_F64 | DYNAMIC_TAG_I64 | DYNAMIC_TAG_U64 => 8,
        DYNAMIC_TAG_I16 | DYNAMIC_TAG_U16 | DYNAMIC_TAG_CHAR => 2,
        DYNAMIC_TAG_VECTOR2 => 8,
        DYNAMIC_TAG_VECTOR3 => 12,
        DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION => 16,
        FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => 16,
        DYNAMIC_TAG_STRING => {
            let length = cursor.read_i32()?;
            if length == -1 {
                return Ok(());
            }
            if length < 0 {
                return Err(invalid_dynamic(owner_kind, owner_type_id, field));
            }
            usize::try_from(length)
                .map_err(|_| invalid_dynamic(owner_kind, owner_type_id, field))?
        }
        _ => return Err(invalid_dynamic(owner_kind, owner_type_id, field)),
    };
    cursor.skip(fixed_size)
}

fn canonicalize_remapped_set(
    field: &DynamicFieldEntry,
    bytes: &mut Vec<u8>,
) -> Result<(), ReferenceTableError> {
    if field.kind != DynamicFieldKind::Set || !field.contains_reference_rid() {
        return Ok(());
    }
    let count_bytes = bytes
        .get(..4)
        .ok_or(ReferenceTableError::MalformedReferencePayload)?;
    let count = i32::from_le_bytes(
        count_bytes
            .try_into()
            .map_err(|_| ReferenceTableError::MalformedReferencePayload)?,
    );
    if count == -1 || count == 0 {
        return Ok(());
    }
    let count =
        usize::try_from(count).map_err(|_| ReferenceTableError::MalformedReferencePayload)?;
    let mut elements = Vec::with_capacity(count);
    for index in 0..count {
        let index =
            i32::try_from(index).map_err(|_| ReferenceTableError::MalformedReferencePayload)?;
        let element = array_get_element_slice(bytes, field.element_tag, index)
            .ok_or(ReferenceTableError::MalformedReferencePayload)?;
        elements.push(element.to_vec());
    }
    elements.sort();
    elements.dedup();
    let total = elements.iter().try_fold(4usize, |total, element| {
        total
            .checked_add(element.len())
            .ok_or(ReferenceTableError::MalformedReferencePayload)
    })?;
    let mut canonical = Vec::with_capacity(total);
    let canonical_count = i32::try_from(elements.len())
        .map_err(|_| ReferenceTableError::MalformedReferencePayload)?;
    canonical.extend_from_slice(&canonical_count.to_le_bytes());
    for element in elements {
        canonical.extend_from_slice(&element);
    }
    *bytes = canonical;
    Ok(())
}

fn write_role_rid(
    payload: &mut [u8],
    offset: usize,
    bytes: &[u8; 8],
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    slot: &ReferenceEdgeSlot,
) -> Result<(), ReferenceTableError> {
    let end = offset.checked_add(bytes.len()).ok_or_else(|| {
        ReferenceTableError::InvalidSchema(format!(
            "{owner_kind:?} type {owner_type_id:#018x} reference role {slot:?} offset overflows"
        ))
    })?;
    let destination = payload.get_mut(offset..end).ok_or_else(|| {
        ReferenceTableError::InvalidSchema(format!(
            "{owner_kind:?} type {owner_type_id:#018x} reference role {slot:?} lies outside its payload"
        ))
    })?;
    destination.copy_from_slice(bytes);
    Ok(())
}

fn detached_dynamic_rid_offsets(
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    field: &DynamicFieldEntry,
    bytes: &[u8],
) -> Result<Vec<usize>, ReferenceTableError> {
    let mut cursor = ReferenceByteCursor::new(bytes);
    let mut offsets = Vec::new();
    let context = DetachedDynamicFieldContext {
        owner_kind,
        owner_type_id,
        field,
    };
    match field.kind {
        DynamicFieldKind::Scalar => collect_detached_role_offsets(
            &mut cursor,
            context,
            field.value_tag,
            &field.value_layout,
            true,
            &mut offsets,
        )?,
        DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => {
            if let Some(count) = cursor.read_collection_count()? {
                for _ in 0..count {
                    collect_detached_role_offsets(
                        &mut cursor,
                        context,
                        field.element_tag,
                        &field.element_layout,
                        true,
                        &mut offsets,
                    )?;
                }
            }
        }
        DynamicFieldKind::Dictionary => {
            if let Some(count) = cursor.read_collection_count()? {
                for _ in 0..count {
                    collect_detached_role_offsets(
                        &mut cursor,
                        context,
                        field.key_tag,
                        &field.key_layout,
                        false,
                        &mut offsets,
                    )?;
                    collect_detached_role_offsets(
                        &mut cursor,
                        context,
                        field.value_tag,
                        &field.value_layout,
                        true,
                        &mut offsets,
                    )?;
                }
            }
        }
    }
    if cursor.at_end() {
        Ok(offsets)
    } else {
        Err(invalid_dynamic(owner_kind, owner_type_id, field))
    }
}

#[derive(Clone, Copy)]
struct DetachedDynamicFieldContext<'a> {
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    field: &'a DynamicFieldEntry,
}

fn collect_detached_role_offsets(
    cursor: &mut ReferenceByteCursor<'_>,
    context: DetachedDynamicFieldContext<'_>,
    tag: u8,
    layout: &[AggregateLeaf],
    allow_references: bool,
    offsets: &mut Vec<usize>,
) -> Result<(), ReferenceTableError> {
    if tag != DYNAMIC_TAG_AGGREGATE {
        return collect_detached_scalar_offset(
            cursor,
            context.owner_kind,
            context.owner_type_id,
            context.field,
            tag,
            allow_references,
            offsets,
        );
    }

    let body_len = cursor.read_nonnegative_i32()?;
    let body_end = cursor
        .position()
        .checked_add(body_len)
        .ok_or_else(|| invalid_dynamic(context.owner_kind, context.owner_type_id, context.field))?;
    if body_end > cursor.len() {
        return Err(invalid_dynamic(
            context.owner_kind,
            context.owner_type_id,
            context.field,
        ));
    }
    for leaf in layout {
        collect_detached_scalar_offset(
            cursor,
            context.owner_kind,
            context.owner_type_id,
            context.field,
            leaf.tag,
            allow_references,
            offsets,
        )?;
    }
    if cursor.position() != body_end {
        return Err(invalid_dynamic(
            context.owner_kind,
            context.owner_type_id,
            context.field,
        ));
    }
    Ok(())
}

fn collect_detached_scalar_offset(
    cursor: &mut ReferenceByteCursor<'_>,
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    field: &DynamicFieldEntry,
    tag: u8,
    allow_references: bool,
    offsets: &mut Vec<usize>,
) -> Result<(), ReferenceTableError> {
    if tag == FIELD_TAG_REFERENCE_RID {
        if !allow_references {
            return Err(ReferenceTableError::InvalidSchema(format!(
                "{owner_kind:?} type {owner_type_id:#018x} field {:?} contains a RID dictionary key",
                field.name
            )));
        }
        offsets.push(cursor.position());
        cursor.skip(8)?;
        return Ok(());
    }

    let fixed_size = match tag {
        DYNAMIC_TAG_F32 | DYNAMIC_TAG_I32 | DYNAMIC_TAG_U32 => 4,
        DYNAMIC_TAG_BOOL | DYNAMIC_TAG_U8 | DYNAMIC_TAG_I8 => 1,
        DYNAMIC_TAG_F64 | DYNAMIC_TAG_I64 | DYNAMIC_TAG_U64 => 8,
        DYNAMIC_TAG_I16 | DYNAMIC_TAG_U16 | DYNAMIC_TAG_CHAR => 2,
        DYNAMIC_TAG_VECTOR2 => 8,
        DYNAMIC_TAG_VECTOR3 => 12,
        DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION => 16,
        FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => 16,
        DYNAMIC_TAG_STRING => {
            let length = cursor.read_i32()?;
            if length == -1 {
                return Ok(());
            }
            if length < 0 {
                return Err(invalid_dynamic(owner_kind, owner_type_id, field));
            }
            usize::try_from(length)
                .map_err(|_| invalid_dynamic(owner_kind, owner_type_id, field))?
        }
        _ => return Err(invalid_dynamic(owner_kind, owner_type_id, field)),
    };
    cursor.skip(fixed_size)
}

fn remap_rid_at(
    bytes: &mut [u8],
    offset: usize,
    remap: &mut impl FnMut(u64) -> Result<ReferenceId, ReferenceTableError>,
) -> Result<(), ReferenceTableError> {
    let end = offset
        .checked_add(8)
        .ok_or(ReferenceTableError::MalformedReferencePayload)?;
    let slot = bytes
        .get_mut(offset..end)
        .ok_or(ReferenceTableError::MalformedReferencePayload)?;
    let raw = u64::from_le_bytes(
        slot.try_into()
            .map_err(|_| ReferenceTableError::MalformedReferencePayload)?,
    );
    slot.copy_from_slice(&remap(raw)?.get().to_le_bytes());
    Ok(())
}

fn invalid_dynamic(
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    field: &DynamicFieldEntry,
) -> ReferenceTableError {
    ReferenceTableError::InvalidDynamicPayload {
        owner_kind,
        owner_type_id,
        field_name: field.name.clone(),
    }
}

fn fixed_field_wire_size(tag: u8) -> Option<usize> {
    match tag {
        DYNAMIC_TAG_BOOL | DYNAMIC_TAG_U8 | DYNAMIC_TAG_I8 => Some(1),
        DYNAMIC_TAG_I16 | DYNAMIC_TAG_U16 | DYNAMIC_TAG_CHAR => Some(2),
        DYNAMIC_TAG_F32 | DYNAMIC_TAG_I32 | DYNAMIC_TAG_U32 => Some(4),
        DYNAMIC_TAG_F64 | DYNAMIC_TAG_I64 | DYNAMIC_TAG_U64 | FIELD_TAG_REFERENCE_RID => Some(8),
        DYNAMIC_TAG_VECTOR2 => Some(8),
        DYNAMIC_TAG_VECTOR3 => Some(12),
        DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION => Some(16),
        FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => Some(16),
        _ => None,
    }
}

fn utf16_ordinal_cmp(left: &str, right: &str) -> CmpOrdering {
    left.encode_utf16().cmp(right.encode_utf16())
}

fn reference_field_role_sort_key(role: &ReferenceFieldRole) -> (u8, &str) {
    match role {
        ReferenceFieldRole::Fixed => (0, ""),
        ReferenceFieldRole::Dynamic {
            role: DynamicReferenceRole::Element,
            aggregate_path,
        } => (1, aggregate_path.as_deref().unwrap_or("")),
        ReferenceFieldRole::Dynamic {
            role: DynamicReferenceRole::Value,
            aggregate_path,
        } => (2, aggregate_path.as_deref().unwrap_or("")),
    }
}

fn validate_mutation_patch_order(
    patches: &[ReferenceMutationPatch],
) -> Result<(), ReferenceTableError> {
    if patches.is_empty() {
        return Err(ReferenceTableError::EmptyMutationPatches);
    }
    for pair in patches.windows(2) {
        match utf16_ordinal_cmp(&pair[0].field_name, &pair[1].field_name) {
            CmpOrdering::Less => {}
            CmpOrdering::Equal => {
                return Err(ReferenceTableError::DuplicateMutationField(
                    pair[0].field_name.clone(),
                ));
            }
            CmpOrdering::Greater => {
                return Err(ReferenceTableError::MutationPatchesOutOfOrder {
                    previous: pair[0].field_name.clone(),
                    next: pair[1].field_name.clone(),
                });
            }
        }
    }
    Ok(())
}

fn payload_fingerprint(payload: &ReferencePayload) -> ReferencePayloadFingerprint {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"acacia-reference-owner-payload-v1");
    bytes.extend_from_slice(&(payload.fixed.len() as u64).to_le_bytes());
    bytes.extend_from_slice(&payload.fixed);
    let mut dynamic = payload.dynamic.iter().collect::<Vec<_>>();
    dynamic.sort_by(|left, right| utf16_ordinal_cmp(left.0, right.0));
    bytes.extend_from_slice(&(dynamic.len() as u64).to_le_bytes());
    for (name, value) in dynamic {
        bytes.extend_from_slice(&(name.len() as u64).to_le_bytes());
        bytes.extend_from_slice(name.as_bytes());
        bytes.extend_from_slice(&(value.len() as u64).to_le_bytes());
        bytes.extend_from_slice(value);
    }
    ReferencePayloadFingerprint {
        low: xxhash_rust::xxh64::xxh64(&bytes, 0x7e3d_1ac4_9912_065b),
        high: xxhash_rust::xxh64::xxh64(&bytes, 0xc93a_ba29_73f6_40dd),
    }
}

struct ReferenceByteCursor<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> ReferenceByteCursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    fn position(&self) -> usize {
        self.position
    }

    fn len(&self) -> usize {
        self.bytes.len()
    }

    fn at_end(&self) -> bool {
        self.position == self.bytes.len()
    }

    fn read_i32(&mut self) -> Result<i32, ReferenceTableError> {
        let bytes = self.take::<4>()?;
        Ok(i32::from_le_bytes(bytes))
    }

    fn read_nonnegative_i32(&mut self) -> Result<usize, ReferenceTableError> {
        let value = self.read_i32()?;
        usize::try_from(value).map_err(|_| ReferenceTableError::MalformedReferencePayload)
    }

    fn read_collection_count(&mut self) -> Result<Option<u32>, ReferenceTableError> {
        let count = self.read_i32()?;
        if count == -1 {
            return Ok(None);
        }
        u32::try_from(count)
            .map(Some)
            .map_err(|_| ReferenceTableError::MalformedReferencePayload)
    }

    fn read_u64(&mut self) -> Result<u64, ReferenceTableError> {
        let bytes = self.take::<8>()?;
        Ok(u64::from_le_bytes(bytes))
    }

    fn skip(&mut self, count: usize) -> Result<(), ReferenceTableError> {
        let end = self
            .position
            .checked_add(count)
            .ok_or(ReferenceTableError::MalformedReferencePayload)?;
        if end > self.bytes.len() {
            return Err(ReferenceTableError::MalformedReferencePayload);
        }
        self.position = end;
        Ok(())
    }

    fn take<const N: usize>(&mut self) -> Result<[u8; N], ReferenceTableError> {
        let end = self
            .position
            .checked_add(N)
            .ok_or(ReferenceTableError::MalformedReferencePayload)?;
        let bytes = self
            .bytes
            .get(self.position..end)
            .ok_or(ReferenceTableError::MalformedReferencePayload)?;
        self.position = end;
        bytes
            .try_into()
            .map_err(|_| ReferenceTableError::MalformedReferencePayload)
    }
}

#[derive(Debug)]
pub struct ScriptReferenceTable {
    schema: Arc<ReferenceSchema>,
    owner: ReferenceOwnerId,
    entity: Option<Entity>,
    next_id: u64,
    revision: u64,
    graph_revision: u64,
    entries: BTreeMap<ReferenceId, ReferenceEntry>,
}

pub struct ReferenceTableTransaction<'a> {
    target: &'a mut ScriptReferenceTable,
    working: ScriptReferenceTable,
}

impl ScriptReferenceTable {
    pub fn new(schema: Arc<ReferenceSchema>) -> Self {
        Self {
            schema,
            owner: mint_reference_owner_id(),
            entity: None,
            next_id: 1,
            revision: 0,
            graph_revision: 1,
            entries: BTreeMap::new(),
        }
    }

    pub fn recreate_empty_mutation_guard(
        schema: Arc<ReferenceSchema>,
        owner: ReferenceOwnerId,
        entity: Entity,
        revision: u64,
    ) -> Result<Self, ReferenceTableError> {
        if revision == 0 {
            return Err(ReferenceTableError::InvalidMutationSource(
                "an empty mutation rollback guard requires a nonzero revision".to_owned(),
            ));
        }
        schema.ensure_valid()?;
        Ok(Self {
            schema,
            owner,
            entity: Some(entity),
            next_id: 1,
            revision,
            graph_revision: revision,
            entries: BTreeMap::new(),
        })
    }

    pub const fn owner(&self) -> ReferenceOwnerId {
        self.owner
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub const fn graph_revision(&self) -> u64 {
        self.graph_revision
    }

    pub const fn entity(&self) -> Option<Entity> {
        self.entity
    }

    pub fn schema(&self) -> &Arc<ReferenceSchema> {
        &self.schema
    }

    pub fn canonical_reference_type_name(&self, concrete_type_id: u64) -> Option<&str> {
        self.schema.reference_type_name(concrete_type_id)
    }

    pub fn bind_entity(&mut self, entity: Entity) -> Result<(), ReferenceTableError> {
        match self.entity {
            Some(current) if current != entity => Err(ReferenceTableError::EntityAlreadyBound {
                current,
                requested: entity,
            }),
            Some(_) => Ok(()),
            None => {
                self.entity = Some(entity);
                Ok(())
            }
        }
    }

    pub fn get(&self, id: ReferenceId) -> Option<&ReferenceEntry> {
        self.entries.get(&id)
    }

    pub fn get_mut(&mut self, id: ReferenceId) -> Option<&mut ReferenceEntry> {
        self.entries.get_mut(&id)
    }

    pub fn iter(&self) -> impl Iterator<Item = (ReferenceId, &ReferenceEntry)> {
        self.entries.iter().map(|(id, entry)| (*id, entry))
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn create(&mut self, concrete_type_id: u64) -> Result<ReferenceId, ReferenceTableError> {
        let mut transaction = self.transaction();
        let id = transaction.create(concrete_type_id)?;
        transaction.commit()?;
        Ok(id)
    }

    pub fn insert(
        &mut self,
        concrete_type_id: u64,
        payload: ReferencePayload,
    ) -> Result<ReferenceId, ReferenceTableError> {
        let mut transaction = self.transaction();
        let id = transaction.insert(concrete_type_id, payload)?;
        transaction.commit()?;
        Ok(id)
    }

    pub fn adopt_graph(
        &mut self,
        nodes: &[DetachedReferenceNode],
        external_owner: Option<ReferenceOwnerId>,
    ) -> Result<Vec<AdoptedReference>, ReferenceTableError> {
        let mut transaction = self.transaction();
        let adopted = transaction.adopt_graph(nodes, external_owner)?;
        transaction.commit()?;
        Ok(adopted)
    }

    pub fn apply_mutation(
        &mut self,
        source: ReferenceMutationSource,
        script_payload: Option<&ReferencePayload>,
        patches: &[ReferenceMutationPatch],
        nodes: &[DetachedReferenceNode],
        external_owner: Option<ReferenceOwnerId>,
    ) -> Result<ReferenceMutation, ReferenceTableError> {
        validate_mutation_patch_order(patches)?;
        self.schema.ensure_valid()?;
        let canonical_owner_type_id = self
            .schema
            .canonical_owner_type_id(source.owner_kind, source.owner_type_id)?;
        let current = match source.owner_kind {
            SerializedTypeOwnerKind::Script => {
                if !source.source_id.is_null() {
                    return Err(ReferenceTableError::InvalidMutationSource(
                        "script mutation source RID must be null".to_owned(),
                    ));
                }
                script_payload.cloned().ok_or_else(|| {
                    ReferenceTableError::InvalidMutationSource(
                        "script mutation requires its complete owner payload".to_owned(),
                    )
                })?
            }
            SerializedTypeOwnerKind::Reference => {
                if source.source_id.is_null() {
                    return Err(ReferenceTableError::InvalidMutationSource(
                        "reference mutation source RID must be nonnull".to_owned(),
                    ));
                }
                if script_payload.is_some() {
                    return Err(ReferenceTableError::InvalidMutationSource(
                        "reference mutation cannot supply a script owner payload".to_owned(),
                    ));
                }
                let entry = self
                    .entries
                    .get(&source.source_id)
                    .ok_or(ReferenceTableError::MissingReference(source.source_id))?;
                if entry.concrete_type_id != canonical_owner_type_id {
                    return Err(ReferenceTableError::MutationSourceTypeMismatch {
                        source_id: source.source_id,
                        expected_type_id: canonical_owner_type_id,
                        actual_type_id: entry.concrete_type_id,
                    });
                }
                let expected_layout = self
                    .schema
                    .reference_layout_id(canonical_owner_type_id)
                    .ok_or(ReferenceTableError::UnknownConcreteType(
                        canonical_owner_type_id,
                    ))?;
                if entry.layout_id != expected_layout {
                    return Err(ReferenceTableError::MutationSourceLayoutMismatch {
                        source_id: source.source_id,
                        expected_layout,
                        actual_layout: entry.layout_id,
                    });
                }
                entry.payload.clone()
            }
        };
        self.schema
            .validate_owner_payload(source.owner_kind, canonical_owner_type_id, &current)?;
        let pre_payload_fingerprint = payload_fingerprint(&current);
        let preexisting = self.entries.keys().copied().collect::<BTreeSet<_>>();
        let minimum_revision = self.next_revision()?;
        let mut transaction = self.transaction();
        let adopted = if nodes.is_empty() {
            if let Some(actual) = external_owner.filter(|owner| *owner != transaction.working.owner)
            {
                return Err(ReferenceTableError::CrossOwner {
                    expected: transaction.working.owner,
                    actual,
                });
            }
            Vec::new()
        } else {
            transaction.adopt_graph(nodes, external_owner)?
        };
        let local_ids = adopted.iter().map(|entry| entry.id).collect::<Vec<_>>();
        let schema = Arc::clone(&transaction.working.schema);
        let owner = transaction.working.owner;
        let next = schema.apply_detached_patches(source, &current, patches, |raw| {
            remap_detached_reference_id(raw, &local_ids, external_owner, owner, &preexisting)
        })?;
        let links =
            schema.validate_owner_payload(source.owner_kind, canonical_owner_type_id, &next)?;
        transaction.working.validate_links(
            (source.owner_kind == SerializedTypeOwnerKind::Reference).then_some(source.source_id),
            &links,
        )?;
        if source.owner_kind == SerializedTypeOwnerKind::Reference {
            transaction
                .working
                .replace_payload_staged(source.source_id, next.clone())?;
        } else if transaction.working.revision < minimum_revision {
            transaction.working.revision = minimum_revision;
        }
        transaction.working.validate_graph()?;
        let post_payload_fingerprint = payload_fingerprint(&next);
        let rollback = ReferenceMutationRollback {
            owner,
            revision: transaction.working.revision,
            source,
            pre_payload_fingerprint,
            post_payload_fingerprint,
            adopted: adopted.clone(),
        };
        transaction.commit()?;
        Ok(ReferenceMutation {
            payload: next,
            adopted,
            rollback,
        })
    }

    pub fn rollback_mutation(
        &mut self,
        source: ReferenceMutationSource,
        script_payload: Option<&ReferencePayload>,
        patches: &[ReferenceMutationPatch],
        rollback: &ReferenceMutationRollback,
    ) -> Result<(ReferencePayload, Vec<CollectedReference>), ReferenceTableError> {
        validate_mutation_patch_order(patches)?;
        if rollback.owner != self.owner {
            return Err(ReferenceTableError::CrossOwner {
                expected: self.owner,
                actual: rollback.owner,
            });
        }
        if rollback.source != source {
            return Err(ReferenceTableError::MutationRollbackSourceMismatch);
        }
        if rollback.revision != self.revision {
            return Err(ReferenceTableError::StaleMutationRollback {
                expected_revision: self.revision,
                actual_revision: rollback.revision,
            });
        }
        let canonical_owner_type_id = self
            .schema
            .canonical_owner_type_id(source.owner_kind, source.owner_type_id)?;
        let current = match source.owner_kind {
            SerializedTypeOwnerKind::Script => {
                if !source.source_id.is_null() {
                    return Err(ReferenceTableError::InvalidMutationSource(
                        "script mutation source RID must be null".to_owned(),
                    ));
                }
                script_payload.cloned().ok_or_else(|| {
                    ReferenceTableError::InvalidMutationSource(
                        "script rollback requires its complete owner payload".to_owned(),
                    )
                })?
            }
            SerializedTypeOwnerKind::Reference => {
                if script_payload.is_some() || source.source_id.is_null() {
                    return Err(ReferenceTableError::InvalidMutationSource(
                        "reference rollback requires a nonnull source RID and no external payload"
                            .to_owned(),
                    ));
                }
                let entry = self
                    .entries
                    .get(&source.source_id)
                    .ok_or(ReferenceTableError::MissingReference(source.source_id))?;
                if entry.concrete_type_id != canonical_owner_type_id {
                    return Err(ReferenceTableError::MutationSourceTypeMismatch {
                        source_id: source.source_id,
                        expected_type_id: canonical_owner_type_id,
                        actual_type_id: entry.concrete_type_id,
                    });
                }
                entry.payload.clone()
            }
        };
        if payload_fingerprint(&current) != rollback.post_payload_fingerprint {
            return Err(ReferenceTableError::MutationPayloadChanged);
        }
        let adopted_ids = rollback
            .adopted
            .iter()
            .map(|entry| entry.id)
            .collect::<Vec<_>>();
        let adopted_set = adopted_ids.iter().copied().collect::<BTreeSet<_>>();
        let preexisting = self
            .entries
            .keys()
            .copied()
            .filter(|id| !adopted_set.contains(id))
            .collect::<BTreeSet<_>>();
        let schema = Arc::clone(&self.schema);
        let owner = self.owner;
        let restored = schema.restore_patches(source, &current, patches, |raw| {
            remap_detached_reference_id(raw, &adopted_ids, Some(owner), owner, &preexisting)
        })?;
        if payload_fingerprint(&restored) != rollback.pre_payload_fingerprint {
            return Err(ReferenceTableError::MutationRollbackPatchMismatch);
        }
        let links =
            schema.validate_owner_payload(source.owner_kind, canonical_owner_type_id, &restored)?;
        let minimum_revision = self.next_revision()?;
        let mut transaction = self.transaction();
        transaction.working.validate_links(
            (source.owner_kind == SerializedTypeOwnerKind::Reference).then_some(source.source_id),
            &links,
        )?;
        if source.owner_kind == SerializedTypeOwnerKind::Reference {
            transaction
                .working
                .replace_payload_staged(source.source_id, restored.clone())?;
        }
        let mut collected = Vec::with_capacity(rollback.adopted.len());
        for adopted in &rollback.adopted {
            let entry = transaction.working.remove_staged(adopted.id)?;
            if entry.concrete_type_id != adopted.concrete_type_id
                || entry.layout_id != adopted.layout_id
            {
                return Err(ReferenceTableError::AdoptionIdentityChanged {
                    reference_id: adopted.id,
                });
            }
            collected.push(CollectedReference {
                id: adopted.id,
                entry,
            });
        }
        if transaction.working.revision < minimum_revision {
            transaction.working.revision = minimum_revision;
        }
        transaction.commit()?;
        Ok((restored, collected))
    }

    pub fn replace_payload(
        &mut self,
        id: ReferenceId,
        payload: ReferencePayload,
    ) -> Result<(), ReferenceTableError> {
        let mut transaction = self.transaction();
        transaction.replace_payload(id, payload)?;
        transaction.commit()
    }

    pub fn replace_fixed(
        &mut self,
        id: ReferenceId,
        fixed: Vec<u8>,
    ) -> Result<(), ReferenceTableError> {
        let mut transaction = self.transaction();
        transaction.replace_fixed(id, fixed)?;
        transaction.commit()
    }

    pub fn replace_dynamic_field(
        &mut self,
        id: ReferenceId,
        field_name: &str,
        bytes: Vec<u8>,
    ) -> Result<(), ReferenceTableError> {
        let source_type_id = self
            .entries
            .get(&id)
            .ok_or(ReferenceTableError::MissingReference(id))?
            .concrete_type_id;
        if self.schema.dynamic_field_contains_reference(
            SerializedTypeOwnerKind::Reference,
            source_type_id,
            field_name,
        )? {
            return Err(ReferenceTableError::ReferenceMutationRequired {
                field_name: field_name.to_owned(),
            });
        }
        let mut transaction = self.transaction();
        transaction.replace_dynamic_field(id, field_name, bytes)?;
        transaction.commit()
    }

    pub fn remove(&mut self, id: ReferenceId) -> Result<ReferenceEntry, ReferenceTableError> {
        let mut transaction = self.transaction();
        let entry = transaction.remove(id)?;
        transaction.commit()?;
        Ok(entry)
    }

    pub fn try_install_gc_handle(
        &mut self,
        id: ReferenceId,
        gc_handle: GCHandle,
    ) -> Result<GCHandle, ReferenceTableError> {
        if gc_handle == GCHandle(0) {
            return Err(ReferenceTableError::NullGcHandle);
        }
        let current = self
            .entries
            .get(&id)
            .ok_or(ReferenceTableError::MissingReference(id))?
            .gc_handle;
        if current != GCHandle(0) {
            return Ok(current);
        }
        let next_graph_revision = self.next_graph_revision()?;
        let entry = self
            .entries
            .get_mut(&id)
            .ok_or(ReferenceTableError::MissingReference(id))?;
        if entry.gc_handle == GCHandle(0) {
            entry.gc_handle = gc_handle;
            self.graph_revision = next_graph_revision;
        }
        Ok(entry.gc_handle)
    }

    pub fn take_gc_handle(&mut self, id: ReferenceId) -> Result<GCHandle, ReferenceTableError> {
        let current = self
            .entries
            .get(&id)
            .ok_or(ReferenceTableError::MissingReference(id))?
            .gc_handle;
        if current == GCHandle(0) {
            return Ok(current);
        }
        let next_graph_revision = self.next_graph_revision()?;
        let entry = self
            .entries
            .get_mut(&id)
            .ok_or(ReferenceTableError::MissingReference(id))?;
        let taken = std::mem::replace(&mut entry.gc_handle, GCHandle(0));
        if taken != GCHandle(0) {
            self.graph_revision = next_graph_revision;
        }
        Ok(taken)
    }

    pub fn preflight_drain_gc_handles(&self) -> Result<usize, ReferenceTableError> {
        let count = self
            .entries
            .values()
            .filter(|entry| entry.gc_handle != GCHandle(0))
            .count();
        if count != 0 {
            self.next_graph_revision()?;
        }
        Ok(count)
    }

    pub fn drain_gc_handles(&mut self) -> Result<Vec<DrainedReferenceHandle>, ReferenceTableError> {
        if self.preflight_drain_gc_handles()? == 0 {
            return Ok(Vec::new());
        }
        let graph_revision = self.next_graph_revision()?;
        let drained = self
            .entries
            .iter_mut()
            .filter_map(|(id, entry)| {
                let gc_handle = std::mem::replace(&mut entry.gc_handle, GCHandle(0));
                (gc_handle != GCHandle(0)).then_some(DrainedReferenceHandle {
                    id: *id,
                    concrete_type_id: entry.concrete_type_id,
                    layout_id: entry.layout_id,
                    gc_handle,
                })
            })
            .collect::<Vec<_>>();
        self.graph_revision = graph_revision;
        Ok(drained)
    }

    pub fn root(&self, id: ReferenceId) -> Result<ReferenceRoot, ReferenceTableError> {
        if !id.is_null() && !self.entries.contains_key(&id) {
            return Err(ReferenceTableError::MissingReference(id));
        }
        Ok(ReferenceRoot {
            owner: self.owner,
            id,
        })
    }

    pub fn resolve_target(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: &str,
        role: ReferenceFieldRole,
        target_rid: ReferenceId,
    ) -> Result<Option<&ReferenceEntry>, ReferenceTableError> {
        self.schema.ensure_valid()?;
        let owner_layout = self.schema.owner_layout(owner_kind, owner_type_id).ok_or(
            ReferenceTableError::UnknownSerializedType {
                owner_kind,
                owner_type_id,
            },
        )?;
        let canonical_owner_type_id = owner_layout.type_id;
        let (_, contract) = self.schema.contract_for(
            owner_kind,
            canonical_owner_type_id,
            field_name,
            role.clone(),
        )?;
        let (slot, _) =
            self.schema
                .role_slot(owner_kind, canonical_owner_type_id, field_name, &role)?;
        if target_rid.is_null() {
            return Ok(None);
        }
        let target = self.entries.get(&target_rid).ok_or_else(|| {
            ReferenceTableError::MissingReferenceTarget {
                source_id: None,
                slot: Box::new(slot.clone()),
                target: target_rid,
            }
        })?;
        if !contract.accepts(target.concrete_type_id) {
            let actual_type = self
                .schema
                .reference_layout(target.concrete_type_id)
                .map(|layout| layout.full_name.clone())
                .unwrap_or_else(|| format!("{:#018x}", target.concrete_type_id));
            return Err(ReferenceTableError::ContractMismatch {
                source_id: None,
                slot: Box::new(slot),
                target: target_rid,
                declared_type: contract.declared_type.clone().into_boxed_str(),
                actual_type: actual_type.into_boxed_str(),
            });
        }
        Ok(Some(target))
    }

    pub fn roots_from_script_payload(
        &self,
        script_type_id: u64,
        payload: &ReferencePayload,
    ) -> Result<Vec<ReferenceRoot>, ReferenceTableError> {
        self.roots_from_owner_payload(SerializedTypeOwnerKind::Script, script_type_id, payload)
    }

    pub fn roots_from_owner_payload(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        payload: &ReferencePayload,
    ) -> Result<Vec<ReferenceRoot>, ReferenceTableError> {
        let links = self
            .schema
            .validate_owner_payload(owner_kind, owner_type_id, payload)?;
        self.validate_links(None, &links)?;
        let roots = links
            .iter()
            .filter_map(|link| (!link.target.is_null()).then_some(link.target))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|id| ReferenceRoot {
                owner: self.owner,
                id,
            })
            .collect();
        Ok(roots)
    }

    pub fn validate_graph(&self) -> Result<(), ReferenceTableError> {
        self.schema.ensure_valid()?;
        for (source, entry) in &self.entries {
            self.validate_links(Some(*source), &entry.links)?;
        }
        Ok(())
    }

    pub fn mark(&self, roots: &[ReferenceRoot]) -> Result<ReferenceMark, ReferenceTableError> {
        self.validate_graph()?;
        let mut reachable = BTreeSet::new();
        let mut pending = Vec::new();
        for root in roots {
            if root.owner != self.owner {
                return Err(ReferenceTableError::CrossOwner {
                    expected: self.owner,
                    actual: root.owner,
                });
            }
            if root.id.is_null() {
                continue;
            }
            if !self.entries.contains_key(&root.id) {
                return Err(ReferenceTableError::MissingReference(root.id));
            }
            pending.push(root.id);
        }

        while let Some(id) = pending.pop() {
            if !reachable.insert(id) {
                continue;
            }
            let entry = self
                .entries
                .get(&id)
                .ok_or(ReferenceTableError::MissingReference(id))?;
            pending.extend(
                entry
                    .links
                    .iter()
                    .filter_map(|link| (!link.target.is_null()).then_some(link.target)),
            );
        }

        Ok(ReferenceMark {
            owner: self.owner,
            revision: self.graph_revision,
            reachable,
        })
    }

    pub fn sweep(
        &mut self,
        mark: ReferenceMark,
    ) -> Result<Vec<CollectedReference>, ReferenceTableError> {
        if mark.owner != self.owner {
            return Err(ReferenceTableError::CrossOwner {
                expected: self.owner,
                actual: mark.owner,
            });
        }
        if mark.revision != self.graph_revision {
            return Err(ReferenceTableError::StaleMark {
                expected_revision: self.graph_revision,
                actual_revision: mark.revision,
            });
        }
        let unreachable = self
            .entries
            .keys()
            .filter(|id| !mark.reachable.contains(id))
            .copied()
            .collect::<Vec<_>>();
        if unreachable.is_empty() {
            return Ok(Vec::new());
        }
        let revision = self.next_revision()?;
        let graph_revision = self.next_graph_revision()?;
        let mut collected = Vec::with_capacity(unreachable.len());
        for id in unreachable {
            let entry = self
                .entries
                .remove(&id)
                .ok_or(ReferenceTableError::MissingReference(id))?;
            collected.push(CollectedReference { id, entry });
        }
        self.revision = revision;
        self.graph_revision = graph_revision;
        Ok(collected)
    }

    pub fn mark_and_sweep(
        &mut self,
        roots: &[ReferenceRoot],
    ) -> Result<Vec<CollectedReference>, ReferenceTableError> {
        let mark = self.mark(roots)?;
        self.sweep(mark)
    }

    fn clone_detached(&self) -> Self {
        let mut entries = self.entries.clone();
        for entry in entries.values_mut() {
            entry.gc_handle = GCHandle(0);
        }
        Self {
            schema: Arc::clone(&self.schema),
            owner: mint_reference_owner_id(),
            entity: None,
            next_id: self.next_id,
            revision: 0,
            graph_revision: 1,
            entries,
        }
    }

    pub fn register(world: &mut World) -> ComponentTypeId {
        world.register_clonable_component::<ScriptReferenceTable>("ScriptReferenceTable")
    }

    pub fn transaction(&mut self) -> ReferenceTableTransaction<'_> {
        let working = self.snapshot();
        ReferenceTableTransaction {
            target: self,
            working,
        }
    }

    pub fn staged_snapshot(&self) -> Self {
        self.snapshot()
    }

    pub fn commit_staged(
        &mut self,
        expected_owner: ReferenceOwnerId,
        expected_revision: u64,
        mut staged: ScriptReferenceTable,
    ) -> Result<(), ReferenceTableError> {
        if self.owner != expected_owner || staged.owner != expected_owner {
            return Err(ReferenceTableError::CrossOwner {
                expected: self.owner,
                actual: staged.owner,
            });
        }
        if self.revision != expected_revision {
            return Err(ReferenceTableError::StaleStagedCommit {
                expected_revision,
                actual_revision: self.revision,
            });
        }
        if self.entity != staged.entity {
            return Err(ReferenceTableError::InvalidMutationSource(
                "staged reference table entity changed before commit".to_owned(),
            ));
        }
        staged.validate_graph()?;
        if self.next_id == staged.next_id && self.entries == staged.entries {
            return Ok(());
        }
        if staged.revision <= self.revision {
            staged.revision = self.next_revision()?;
        }
        *self = staged;
        Ok(())
    }

    fn snapshot(&self) -> Self {
        Self {
            schema: Arc::clone(&self.schema),
            owner: self.owner,
            entity: self.entity,
            next_id: self.next_id,
            revision: self.revision,
            graph_revision: self.graph_revision,
            entries: self.entries.clone(),
        }
    }

    fn next_revision(&self) -> Result<u64, ReferenceTableError> {
        self.revision
            .checked_add(1)
            .ok_or(ReferenceTableError::RevisionExhausted)
    }

    fn next_graph_revision(&self) -> Result<u64, ReferenceTableError> {
        self.graph_revision
            .checked_add(1)
            .ok_or(ReferenceTableError::RevisionExhausted)
    }

    fn allocate_id(&mut self) -> Result<ReferenceId, ReferenceTableError> {
        if self.next_id > MAX_REFERENCE_ID {
            return Err(ReferenceTableError::ReferenceIdExhausted);
        }
        let id = ReferenceId::new(self.next_id)?;
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or(ReferenceTableError::ReferenceIdExhausted)?;
        Ok(id)
    }

    fn create_staged(&mut self, concrete_type_id: u64) -> Result<ReferenceId, ReferenceTableError> {
        let payload = self.schema.default_reference_payload(concrete_type_id)?;
        self.insert_staged(concrete_type_id, payload)
    }

    fn insert_staged(
        &mut self,
        concrete_type_id: u64,
        payload: ReferencePayload,
    ) -> Result<ReferenceId, ReferenceTableError> {
        let entry = self
            .schema
            .build_reference_entry(concrete_type_id, payload, GCHandle(0))?;
        let revision = self.next_revision()?;
        let graph_revision = self.next_graph_revision()?;
        let id = self.allocate_id()?;
        self.entries.insert(id, entry);
        self.revision = revision;
        self.graph_revision = graph_revision;
        Ok(id)
    }

    fn adopt_graph_staged(
        &mut self,
        nodes: &[DetachedReferenceNode],
        external_owner: Option<ReferenceOwnerId>,
    ) -> Result<Vec<AdoptedReference>, ReferenceTableError> {
        if nodes.is_empty() {
            return Err(ReferenceTableError::EmptyDetachedGraph);
        }
        if let Some(actual) = external_owner.filter(|owner| *owner != self.owner) {
            return Err(ReferenceTableError::CrossOwner {
                expected: self.owner,
                actual,
            });
        }
        u64::try_from(nodes.len())
            .ok()
            .filter(|count| *count <= MAX_REFERENCE_ID)
            .ok_or(ReferenceTableError::DetachedGraphTooLarge(nodes.len()))?;

        let preexisting = self.entries.keys().copied().collect::<BTreeSet<_>>();
        let ids = (0..nodes.len())
            .map(|_| self.allocate_id())
            .collect::<Result<Vec<_>, _>>()?;
        let schema = Arc::clone(&self.schema);
        let mut adopted = Vec::with_capacity(nodes.len());

        for (index, node) in nodes.iter().enumerate() {
            let payload =
                schema.remap_detached_payload(node.concrete_type_id, &node.payload, |raw| {
                    remap_detached_reference_id(raw, &ids, external_owner, self.owner, &preexisting)
                })?;
            let entry =
                schema.build_reference_entry(node.concrete_type_id, payload, GCHandle(0))?;
            let id = ids[index];
            let local_id = u64::try_from(index + 1)
                .map_err(|_| ReferenceTableError::DetachedGraphTooLarge(nodes.len()))?;
            adopted.push(AdoptedReference {
                local_id,
                id,
                concrete_type_id: entry.concrete_type_id,
                layout_id: entry.layout_id,
            });
            self.entries.insert(id, entry);
            self.revision = self.next_revision()?;
            self.graph_revision = self.next_graph_revision()?;
        }
        self.validate_graph()?;
        Ok(adopted)
    }

    fn insert_loaded_staged(
        &mut self,
        id: ReferenceId,
        concrete_type_id: u64,
        payload: ReferencePayload,
    ) -> Result<(), ReferenceTableError> {
        if id.is_null() {
            return Err(ReferenceTableError::NullReferenceId);
        }
        if self.entries.contains_key(&id) {
            return Err(ReferenceTableError::DuplicateReference(id));
        }
        let entry = self
            .schema
            .build_reference_entry(concrete_type_id, payload, GCHandle(0))?;
        let revision = self.next_revision()?;
        let graph_revision = self.next_graph_revision()?;
        self.next_id = self.next_id.max(
            id.get()
                .checked_add(1)
                .ok_or(ReferenceTableError::ReferenceIdExhausted)?,
        );
        self.entries.insert(id, entry);
        self.revision = revision;
        self.graph_revision = graph_revision;
        Ok(())
    }

    fn replace_payload_staged(
        &mut self,
        id: ReferenceId,
        payload: ReferencePayload,
    ) -> Result<(), ReferenceTableError> {
        let current = self
            .entries
            .get(&id)
            .ok_or(ReferenceTableError::MissingReference(id))?;
        let concrete_type_id = current.concrete_type_id;
        let gc_handle = current.gc_handle;
        let previous_payload = current.payload.clone();
        let previous_owner_revision = current.owner_revision;
        let previous_fixed_revision = current.fixed_revision;
        let previous_dynamic_revisions = current.dynamic_revisions.clone();
        let previous_links = current.links.clone();
        if previous_payload == payload {
            return Ok(());
        }
        let mut entry = self
            .schema
            .build_reference_entry(concrete_type_id, payload, gc_handle)?;
        entry.concrete_type_id = concrete_type_id;
        entry.owner_revision = previous_owner_revision
            .checked_add(1)
            .ok_or(ReferenceTableError::RevisionExhausted)?;
        entry.fixed_revision = if previous_payload.fixed != entry.payload.fixed {
            previous_fixed_revision
                .checked_add(1)
                .ok_or(ReferenceTableError::RevisionExhausted)?
        } else {
            previous_fixed_revision
        };
        for (field_name, bytes) in &entry.payload.dynamic {
            let previous_revision = previous_dynamic_revisions
                .get(field_name)
                .copied()
                .unwrap_or(0);
            let changed = previous_payload.dynamic.get(field_name) != Some(bytes);
            let next = if changed {
                previous_revision
                    .checked_add(1)
                    .ok_or(ReferenceTableError::RevisionExhausted)?
            } else {
                previous_revision.max(1)
            };
            entry.dynamic_revisions.insert(field_name.clone(), next);
        }
        let revision = self.next_revision()?;
        let graph_revision = if previous_links != entry.links {
            Some(self.next_graph_revision()?)
        } else {
            None
        };
        self.entries.insert(id, entry);
        self.revision = revision;
        if let Some(graph_revision) = graph_revision {
            self.graph_revision = graph_revision;
        }
        Ok(())
    }

    fn remove_staged(&mut self, id: ReferenceId) -> Result<ReferenceEntry, ReferenceTableError> {
        if !self.entries.contains_key(&id) {
            return Err(ReferenceTableError::MissingReference(id));
        }
        let revision = self.next_revision()?;
        let graph_revision = self.next_graph_revision()?;
        let entry = self
            .entries
            .remove(&id)
            .ok_or(ReferenceTableError::MissingReference(id))?;
        self.revision = revision;
        self.graph_revision = graph_revision;
        Ok(entry)
    }

    fn validate_links(
        &self,
        source: Option<ReferenceId>,
        links: &[ReferenceLink],
    ) -> Result<(), ReferenceTableError> {
        for link in links {
            if link.target.is_null() {
                continue;
            }
            let target = self.entries.get(&link.target).ok_or_else(|| {
                ReferenceTableError::MissingReferenceTarget {
                    source_id: source,
                    slot: Box::new(link.slot.clone()),
                    target: link.target,
                }
            })?;
            let contract = self.schema.contracts.get(link.contract_id).ok_or_else(|| {
                ReferenceTableError::InvalidSchema(format!(
                    "derived reference edge names absent contract {}",
                    link.contract_id
                ))
            })?;
            if !contract.accepts(target.concrete_type_id) {
                let actual_type = self
                    .schema
                    .reference_layout(target.concrete_type_id)
                    .map(|layout| layout.full_name.clone())
                    .unwrap_or_else(|| format!("{:#018x}", target.concrete_type_id));
                return Err(ReferenceTableError::ContractMismatch {
                    source_id: source,
                    slot: Box::new(link.slot.clone()),
                    target: link.target,
                    declared_type: contract.declared_type.clone().into_boxed_str(),
                    actual_type: actual_type.into_boxed_str(),
                });
            }
        }
        Ok(())
    }
}

fn remap_detached_reference_id(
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

fn tables_equal_ignoring_handles(
    left: &ScriptReferenceTable,
    right: &ScriptReferenceTable,
) -> bool {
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
        self.working
            .insert_loaded_staged(id, concrete_type_id, payload)
    }

    pub fn replace_payload(
        &mut self,
        id: ReferenceId,
        payload: ReferencePayload,
    ) -> Result<(), ReferenceTableError> {
        self.working.replace_payload_staged(id, payload)
    }

    pub fn replace_fixed(
        &mut self,
        id: ReferenceId,
        fixed: Vec<u8>,
    ) -> Result<(), ReferenceTableError> {
        let current = self
            .working
            .get(id)
            .ok_or(ReferenceTableError::MissingReference(id))?;
        let payload = ReferencePayload::new(fixed, current.payload.dynamic.clone());
        self.working.replace_payload_staged(id, payload)
    }

    pub fn replace_dynamic_field(
        &mut self,
        id: ReferenceId,
        field_name: &str,
        bytes: Vec<u8>,
    ) -> Result<(), ReferenceTableError> {
        let current = self
            .working
            .get(id)
            .ok_or(ReferenceTableError::MissingReference(id))?;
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
            return Err(ReferenceTableError::NullGcHandle);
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
        if self.target.next_id == self.working.next_id
            && self.target.entries == self.working.entries
        {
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
    #[error(
        "reference mark revision {actual_revision} is stale; table revision is {expected_revision}"
    )]
    StaleMark {
        expected_revision: u64,
        actual_revision: u64,
    },
    #[error(
        "staged reference commit expected revision {expected_revision}, but live table is {actual_revision}"
    )]
    StaleStagedCommit {
        expected_revision: u64,
        actual_revision: u64,
    },
    #[error("reference table is bound to {current:?}, not requested entity {requested:?}")]
    EntityAlreadyBound { current: Entity, requested: Entity },
    #[error("GC handle zero is reserved for an unattached managed shell")]
    NullGcHandle,
    #[error("reference table mutation revision is exhausted")]
    RevisionExhausted,
    #[error("invalid reference schema: {0}")]
    InvalidSchema(String),
    #[error("unknown concrete reference type {0:#018x}")]
    UnknownConcreteType(u64),
    #[error("reference type {full_name:?} ({concrete_type_id:#018x}) is not factory eligible")]
    ReferenceTypeNotFactoryEligible {
        concrete_type_id: u64,
        full_name: String,
    },
    #[error("unknown {owner_kind:?} serialized type {owner_type_id:#018x}")]
    UnknownSerializedType {
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
    },
    #[error(
        "{owner_kind:?} type {owner_type_id:#018x} fixed payload has {actual} bytes; expected {expected}"
    )]
    FixedPayloadSize {
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        expected: usize,
        actual: usize,
    },
    #[error(
        "{owner_kind:?} type {owner_type_id:#018x} payload contains unexpected dynamic field {field_name:?}"
    )]
    UnexpectedDynamicField {
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: String,
    },
    #[error(
        "Reference type {owner_type_id:#018x} dynamic field {field_name:?} appears through both {first:?} and {second:?}"
    )]
    DynamicFieldAliasConflict {
        owner_type_id: u64,
        field_name: String,
        first: String,
        second: String,
    },
    #[error(
        "{owner_kind:?} type {owner_type_id:#018x} payload is missing dynamic field {field_name:?}"
    )]
    MissingDynamicField {
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: String,
    },
    #[error(
        "{owner_kind:?} type {owner_type_id:#018x} dynamic field {field_name:?} has invalid bytes"
    )]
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
    #[error(
        "owner-payload mutation patches are not in .NET ordinal order: {previous:?} precedes {next:?}"
    )]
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
    #[error(
        "reference mutation source {source_id:?} has layout {actual_layout:?}, expected {expected_layout:?}"
    )]
    MutationSourceLayoutMismatch {
        source_id: ReferenceId,
        expected_layout: ReferenceLayoutId,
        actual_layout: ReferenceLayoutId,
    },
    #[error("mutation rollback source identity does not match its token")]
    MutationRollbackSourceMismatch,
    #[error(
        "mutation rollback revision {actual_revision} is stale; table revision is {expected_revision}"
    )]
    StaleMutationRollback {
        expected_revision: u64,
        actual_revision: u64,
    },
    #[error("mutation owner payload changed after commit")]
    MutationPayloadChanged,
    #[error("mutation rollback patches do not restore the exact prior owner payload")]
    MutationRollbackPatchMismatch,
    #[error(
        "serialized-reference field {field_name:?} must be written through atomic reference mutation"
    )]
    ReferenceMutationRequired { field_name: String },
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use acacia_core::Entity;

    use super::*;
    use crate::field_map::{
        DynamicFieldDefault, FieldEntry, FieldMapMetadata, ReferenceBinding, ReferenceContract,
        ReferenceContractId, ReferenceImplementer, ReferenceTypeEntry, DYNAMIC_TAG_STRING,
    };

    const SCRIPT: u64 = 0x51;
    const TYPE_A: u64 = 0xa1;
    const TYPE_B: u64 = 0xb2;

    #[derive(Default)]
    struct Targets {
        fixed: u64,
        scalar: u64,
        array: Vec<u64>,
        list: Vec<u64>,
        set: Vec<u64>,
        lookup: Vec<(String, u64)>,
        aggregates: Vec<u64>,
    }

    fn field_blob(
        type_id: u64,
        blob_size: u32,
        fields: Vec<FieldEntry>,
        dynamic_fields: Vec<DynamicFieldEntry>,
        dynamic_defaults: Vec<DynamicFieldDefault>,
    ) -> FieldBlobEntry {
        FieldBlobEntry {
            network_schema_id: 0,
            type_id,
            layout_fingerprint: 0,
            type_aliases: Vec::new(),
            blob_size,
            blob_alignment: if blob_size == 0 { 1 } else { 8 },
            fields,
            dynamic_fields,
            default_blob: vec![0; blob_size as usize],
            dynamic_defaults,
        }
    }

    fn direct_dynamic(name: &str, kind: DynamicFieldKind) -> DynamicFieldEntry {
        let (element_tag, value_tag) = match kind {
            DynamicFieldKind::Scalar => (0, FIELD_TAG_REFERENCE_RID),
            _ => (FIELD_TAG_REFERENCE_RID, 0),
        };
        DynamicFieldEntry {
            replication: Default::default(),
            kind,
            element_tag,
            key_tag: 0,
            value_tag,
            name: name.to_owned(),
            aliases: Vec::new(),
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        }
    }

    fn fixture_metadata() -> FieldMapMetadata {
        let aggregate_layout = vec![AggregateLeaf {
            path: "Child".to_owned(),
            tag: FIELD_TAG_REFERENCE_RID,
            aliases: Vec::new(),
        }];
        let dynamic_fields = vec![
            direct_dynamic("Scalar", DynamicFieldKind::Scalar),
            direct_dynamic("Array", DynamicFieldKind::Array),
            direct_dynamic("List", DynamicFieldKind::List),
            direct_dynamic("Set", DynamicFieldKind::Set),
            DynamicFieldEntry {
                replication: Default::default(),
                kind: DynamicFieldKind::Dictionary,
                element_tag: 0,
                key_tag: DYNAMIC_TAG_STRING,
                value_tag: DYNAMIC_TAG_AGGREGATE,
                name: "Lookup".to_owned(),
                aliases: Vec::new(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: aggregate_layout.clone(),
            },
            DynamicFieldEntry {
                replication: Default::default(),
                kind: DynamicFieldKind::Array,
                element_tag: DYNAMIC_TAG_AGGREGATE,
                key_tag: 0,
                value_tag: 0,
                name: "Aggregates".to_owned(),
                aliases: Vec::new(),
                element_layout: aggregate_layout,
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            },
        ];
        let dynamic_defaults = dynamic_fields
            .iter()
            .map(|field| DynamicFieldDefault {
                name: field.name.clone(),
                bytes: if field.kind == DynamicFieldKind::Scalar {
                    0u64.to_le_bytes().to_vec()
                } else {
                    0i32.to_le_bytes().to_vec()
                },
            })
            .collect();
        let type_a = ReferenceTypeEntry {
            full_name: "Game.ReferenceA".to_owned(),
            factory_eligible: true,
            field_blob: field_blob(
                TYPE_A,
                8,
                vec![FieldEntry {
                    replication: Default::default(),
                    type_tag: FIELD_TAG_REFERENCE_RID,
                    ecs_offset: 0,
                    name: "Next".to_owned(),
                    aliases: Vec::new(),
                }],
                dynamic_fields,
                dynamic_defaults,
            ),
        };
        let type_b = ReferenceTypeEntry {
            full_name: "Game.ReferenceB".to_owned(),
            factory_eligible: true,
            field_blob: field_blob(
                TYPE_B,
                4,
                vec![FieldEntry {
                    replication: Default::default(),
                    type_tag: DYNAMIC_TAG_I32,
                    ecs_offset: 0,
                    name: "Value".to_owned(),
                    aliases: Vec::new(),
                }],
                Vec::new(),
                Vec::new(),
            ),
        };
        let script = field_blob(
            SCRIPT,
            8,
            vec![FieldEntry {
                replication: Default::default(),
                type_tag: FIELD_TAG_REFERENCE_RID,
                ecs_offset: 0,
                name: "Root".to_owned(),
                aliases: Vec::new(),
            }],
            Vec::new(),
            Vec::new(),
        );
        let contracts = vec![
            ReferenceContract {
                declared_type: "Game.IReference".to_owned(),
                implementers: vec![
                    ReferenceImplementer {
                        full_name: "Game.ReferenceA".to_owned(),
                        type_id: TYPE_A,
                    },
                    ReferenceImplementer {
                        full_name: "Game.ReferenceB".to_owned(),
                        type_id: TYPE_B,
                    },
                ],
            },
            ReferenceContract {
                declared_type: "Game.ReferenceB".to_owned(),
                implementers: vec![ReferenceImplementer {
                    full_name: "Game.ReferenceB".to_owned(),
                    type_id: TYPE_B,
                }],
            },
        ];
        let mut bindings = vec![
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Script,
                owner_type_id: SCRIPT,
                field_name: "Root".to_owned(),
                role: ReferenceFieldRole::Fixed,
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: TYPE_A,
                field_name: "Next".to_owned(),
                role: ReferenceFieldRole::Fixed,
                contract_id: ReferenceContractId(0),
            },
        ];
        for (field_name, role) in [
            ("Scalar", DynamicReferenceRole::Value),
            ("Array", DynamicReferenceRole::Element),
            ("List", DynamicReferenceRole::Element),
            ("Set", DynamicReferenceRole::Element),
        ] {
            bindings.push(ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: TYPE_A,
                field_name: field_name.to_owned(),
                role: ReferenceFieldRole::Dynamic {
                    role,
                    aggregate_path: None,
                },
                contract_id: ReferenceContractId(0),
            });
        }
        bindings.push(ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Reference,
            owner_type_id: TYPE_A,
            field_name: "Lookup".to_owned(),
            role: ReferenceFieldRole::Dynamic {
                role: DynamicReferenceRole::Value,
                aggregate_path: Some("Child".to_owned()),
            },
            contract_id: ReferenceContractId(1),
        });
        bindings.push(ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Reference,
            owner_type_id: TYPE_A,
            field_name: "Aggregates".to_owned(),
            role: ReferenceFieldRole::Dynamic {
                role: DynamicReferenceRole::Element,
                aggregate_path: Some("Child".to_owned()),
            },
            contract_id: ReferenceContractId(0),
        });
        crate::field_map::seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
            script_types: vec![script],
            reference_types: vec![type_a, type_b],
            reference_contracts: contracts,
            reference_bindings: bindings,
        })
        .expect("seal canonical reference-table fixture metadata")
    }

    fn schema() -> Arc<ReferenceSchema> {
        FieldMapResource::from_metadata(fixture_metadata()).reference_schema()
    }

    fn new_table() -> ScriptReferenceTable {
        ScriptReferenceTable::new(schema())
    }

    #[test]
    fn reference_payload_dynamic_aliases_canonicalize_before_validation_and_reject_duplicates() {
        const TYPE_A_ALIAS: u64 = 0xa0;
        let mut metadata = fixture_metadata();
        let type_a = metadata
            .reference_types
            .iter_mut()
            .find(|entry| entry.field_blob.type_id == TYPE_A)
            .unwrap();
        type_a.field_blob.type_aliases.push(TYPE_A_ALIAS);
        type_a
            .field_blob
            .dynamic_fields
            .iter_mut()
            .find(|field| field.name == "Scalar")
            .unwrap()
            .aliases = vec!["OldScalar".to_owned(), "OlderScalar".to_owned()];
        let schema = FieldMapResource::from_metadata(metadata).reference_schema();
        let canonical = payload_a(Targets::default());

        let mut aliased = canonical.clone();
        let scalar = aliased.dynamic.remove("Scalar").unwrap();
        aliased.dynamic.insert("OldScalar".to_owned(), scalar);
        let (type_id, normalized) = schema
            .canonicalize_reference_payload(TYPE_A_ALIAS, &aliased)
            .unwrap();
        assert_eq!(type_id, TYPE_A);
        assert_eq!(normalized, canonical);

        let mut canonical_and_alias = canonical.clone();
        canonical_and_alias
            .dynamic
            .insert("OldScalar".to_owned(), 0u64.to_le_bytes().to_vec());
        assert!(matches!(
            schema.canonicalize_reference_payload(TYPE_A, &canonical_and_alias),
            Err(ReferenceTableError::DynamicFieldAliasConflict { field_name, .. })
                if field_name == "Scalar"
        ));

        let mut aliases = canonical.clone();
        aliases.dynamic.remove("Scalar");
        aliases
            .dynamic
            .insert("OldScalar".to_owned(), 0u64.to_le_bytes().to_vec());
        aliases
            .dynamic
            .insert("OlderScalar".to_owned(), 0u64.to_le_bytes().to_vec());
        assert!(matches!(
            schema.canonicalize_reference_payload(TYPE_A, &aliases),
            Err(ReferenceTableError::DynamicFieldAliasConflict { field_name, .. })
                if field_name == "Scalar"
        ));
    }

    fn push_collection(out: &mut Vec<u8>, values: &[u64]) {
        out.extend_from_slice(&(values.len() as i32).to_le_bytes());
        for value in values {
            out.extend_from_slice(&value.to_le_bytes());
        }
    }

    fn payload_a(targets: Targets) -> ReferencePayload {
        let mut dynamic = BTreeMap::new();
        dynamic.insert("Scalar".to_owned(), targets.scalar.to_le_bytes().to_vec());
        for (name, values) in [
            ("Array", targets.array),
            ("List", targets.list),
            ("Set", targets.set),
        ] {
            let mut bytes = Vec::new();
            push_collection(&mut bytes, &values);
            dynamic.insert(name.to_owned(), bytes);
        }
        let mut lookup = Vec::new();
        lookup.extend_from_slice(&(targets.lookup.len() as i32).to_le_bytes());
        for (key, target) in targets.lookup {
            lookup.extend_from_slice(&(key.len() as i32).to_le_bytes());
            lookup.extend_from_slice(key.as_bytes());
            lookup.extend_from_slice(&8i32.to_le_bytes());
            lookup.extend_from_slice(&target.to_le_bytes());
        }
        dynamic.insert("Lookup".to_owned(), lookup);
        let mut aggregates = Vec::new();
        aggregates.extend_from_slice(&(targets.aggregates.len() as i32).to_le_bytes());
        for target in targets.aggregates {
            aggregates.extend_from_slice(&8i32.to_le_bytes());
            aggregates.extend_from_slice(&target.to_le_bytes());
        }
        dynamic.insert("Aggregates".to_owned(), aggregates);
        ReferencePayload::new(targets.fixed.to_le_bytes().to_vec(), dynamic)
    }

    fn payload_b(value: i32) -> ReferencePayload {
        ReferencePayload::new(value.to_le_bytes().to_vec(), BTreeMap::new())
    }

    fn detached_a(targets: Targets) -> DetachedReferenceNode {
        DetachedReferenceNode::new(TYPE_A, payload_a(targets))
    }

    fn detached_b(value: i32) -> DetachedReferenceNode {
        DetachedReferenceNode::new(TYPE_B, payload_b(value))
    }

    #[test]
    fn owner_payload_remap_nulls_direct_and_aggregate_roles_and_collapses_sets() {
        let payload = payload_a(Targets {
            fixed: 2,
            scalar: 3,
            array: vec![2, 4],
            list: vec![3],
            set: vec![2, 3],
            lookup: vec![("Key".to_owned(), 2)],
            aggregates: vec![3],
        });
        let remapped = schema()
            .remap_owner_payload_references(
                SerializedTypeOwnerKind::Reference,
                TYPE_A,
                &payload,
                |target| {
                    Ok(if matches!(target.get(), 2 | 3) {
                        ReferenceId::NULL
                    } else {
                        target
                    })
                },
            )
            .unwrap();
        assert_eq!(
            remapped,
            payload_a(Targets {
                fixed: 0,
                scalar: 0,
                array: vec![0, 4],
                list: vec![0],
                set: vec![0],
                lookup: vec![("Key".to_owned(), 0)],
                aggregates: vec![0],
            })
        );
    }

    #[test]
    fn owner_payload_role_surface_reads_and_rewrites_exact_dynamic_aggregate_slot() {
        let payload = payload_a(Targets {
            fixed: 1,
            scalar: 2,
            array: vec![3, 4],
            list: vec![5],
            set: vec![6, 7],
            lookup: vec![("Key".to_owned(), 8)],
            aggregates: vec![9, 10],
        });
        let schema = schema();
        let roles = schema
            .owner_payload_reference_roles(SerializedTypeOwnerKind::Reference, TYPE_A, &payload)
            .unwrap();
        let aggregate = roles
            .iter()
            .find(|role| {
                role.slot()
                    == &ReferenceEdgeSlot::Dynamic {
                        field: "Aggregates".to_owned(),
                        index: Some(1),
                        aggregate_path: Some("Child".to_owned()),
                    }
            })
            .unwrap();
        assert_eq!(aggregate.target(), ReferenceId::new(10).unwrap());
        assert_eq!(aggregate.storage(), ReferenceEdgeStorage::Array);
        assert!(aggregate.contract().accepts(TYPE_A));
        assert!(aggregate.contract().accepts(TYPE_B));

        let replaced = schema
            .replace_owner_payload_reference(
                SerializedTypeOwnerKind::Reference,
                TYPE_A,
                &payload,
                aggregate.slot(),
                ReferenceRoleReplacement::Reference {
                    id: ReferenceId::new(42).unwrap(),
                    concrete_type_id: TYPE_B,
                },
            )
            .unwrap();
        assert_eq!(
            replaced,
            payload_a(Targets {
                fixed: 1,
                scalar: 2,
                array: vec![3, 4],
                list: vec![5],
                set: vec![6, 7],
                lookup: vec![("Key".to_owned(), 8)],
                aggregates: vec![9, 42],
            })
        );
    }

    #[test]
    fn owner_payload_role_surface_validates_contract_and_canonicalizes_sets() {
        let payload = payload_a(Targets {
            set: vec![2, 3],
            lookup: vec![("Key".to_owned(), 4)],
            ..Targets::default()
        });
        let schema = schema();
        let roles = schema
            .owner_payload_reference_roles(SerializedTypeOwnerKind::Reference, TYPE_A, &payload)
            .unwrap();
        let lookup = roles
            .iter()
            .find(|role| {
                role.slot()
                    == &ReferenceEdgeSlot::Dynamic {
                        field: "Lookup".to_owned(),
                        index: Some(0),
                        aggregate_path: Some("Child".to_owned()),
                    }
            })
            .unwrap();
        let mismatch = schema
            .replace_owner_payload_reference(
                SerializedTypeOwnerKind::Reference,
                TYPE_A,
                &payload,
                lookup.slot(),
                ReferenceRoleReplacement::Reference {
                    id: ReferenceId::new(9).unwrap(),
                    concrete_type_id: TYPE_A,
                },
            )
            .unwrap_err();
        assert!(matches!(
            mismatch,
            ReferenceTableError::ContractMismatch { .. }
        ));

        let set = roles
            .iter()
            .find(|role| {
                role.slot()
                    == &ReferenceEdgeSlot::Dynamic {
                        field: "Set".to_owned(),
                        index: Some(0),
                        aggregate_path: None,
                    }
            })
            .unwrap();
        let replaced = schema
            .replace_owner_payload_reference(
                SerializedTypeOwnerKind::Reference,
                TYPE_A,
                &payload,
                set.slot(),
                ReferenceRoleReplacement::Reference {
                    id: ReferenceId::new(3).unwrap(),
                    concrete_type_id: TYPE_A,
                },
            )
            .unwrap();
        assert_eq!(
            replaced.dynamic()["Set"],
            [1i32.to_le_bytes().as_slice(), 3u64.to_le_bytes().as_slice()].concat()
        );
    }

    #[test]
    fn adopts_local_cycles_and_sharing_with_stable_local_mapping() {
        let mut table = new_table();
        let nodes = vec![
            detached_a(Targets {
                fixed: 1,
                scalar: 2,
                array: vec![2, 2],
                aggregates: vec![1, 2],
                ..Targets::default()
            }),
            detached_b(17),
        ];

        let adopted = table.adopt_graph(&nodes, None).unwrap();
        assert_eq!(adopted.len(), 2);
        assert_eq!(adopted[0].local_id(), 1);
        assert_eq!(adopted[0].id().get(), 1);
        assert_eq!(adopted[1].local_id(), 2);
        assert_eq!(adopted[1].id().get(), 2);
        let links = table.get(adopted[0].id()).unwrap().links();
        assert_eq!(
            links
                .iter()
                .filter(|link| link.target() == adopted[0].id())
                .count(),
            2
        );
        assert_eq!(
            links
                .iter()
                .filter(|link| link.target() == adopted[1].id())
                .count(),
            4
        );
        table.validate_graph().unwrap();
    }

    #[test]
    fn adoption_accepts_only_exact_preexisting_external_owner_and_id() {
        let mut table = new_table();
        let external = table.create(TYPE_B).unwrap();
        let encoded = DETACHED_REFERENCE_EXTERNAL_FLAG | external.get();
        let adopted = table
            .adopt_graph(
                &[detached_a(Targets {
                    fixed: encoded,
                    ..Targets::default()
                })],
                Some(table.owner()),
            )
            .unwrap();
        assert_eq!(
            table.get(adopted[0].id()).unwrap().links()[0].target(),
            external
        );

        let other_owner = new_table().owner();
        let before_len = table.len();
        let before_revision = table.revision();
        assert!(matches!(
            table.adopt_graph(
                &[detached_a(Targets {
                    fixed: encoded,
                    ..Targets::default()
                })],
                Some(other_owner),
            ),
            Err(ReferenceTableError::CrossOwner { .. })
        ));
        assert_eq!(table.len(), before_len);
        assert_eq!(table.revision(), before_revision);

        let missing = DETACHED_REFERENCE_EXTERNAL_FLAG | 77;
        assert!(matches!(
            table.adopt_graph(
                &[detached_a(Targets {
                    fixed: missing,
                    ..Targets::default()
                })],
                Some(table.owner()),
            ),
            Err(ReferenceTableError::MissingExternalReference(id)) if id.get() == 77
        ));
        assert_eq!(table.len(), before_len);
    }

    #[test]
    fn failed_adoption_rolls_back_allocations_and_payload_remapping() {
        let mut table = new_table();
        let error = table
            .adopt_graph(
                &[detached_a(Targets {
                    fixed: 2,
                    ..Targets::default()
                })],
                None,
            )
            .unwrap_err();
        assert!(matches!(
            error,
            ReferenceTableError::DetachedReferenceOutOfRange {
                local_id: 2,
                node_count: 1
            }
        ));
        assert!(table.is_empty());
        assert_eq!(table.create(TYPE_B).unwrap().get(), 1);

        let before_revision = table.revision();
        let contract_error = table
            .adopt_graph(
                &[
                    detached_a(Targets {
                        lookup: vec![("bad".to_owned(), 1)],
                        ..Targets::default()
                    }),
                    detached_b(2),
                ],
                None,
            )
            .unwrap_err();
        assert!(matches!(
            contract_error,
            ReferenceTableError::ContractMismatch { .. }
        ));
        assert_eq!(table.len(), 1);
        assert_eq!(table.revision(), before_revision);
    }

    #[test]
    fn generalized_script_mutation_adopts_and_rolls_back_exact_payload_and_handle() {
        let mut table = new_table();
        let current = ReferencePayload::new(0u64.to_le_bytes().to_vec(), BTreeMap::new());
        let patches = vec![ReferenceMutationPatch::new(
            "Root".to_owned(),
            0u64.to_le_bytes().to_vec(),
            1u64.to_le_bytes().to_vec(),
        )];
        let mutation = table
            .apply_mutation(
                ReferenceMutationSource::script(SCRIPT),
                Some(&current),
                &patches,
                &[detached_b(7)],
                None,
            )
            .unwrap();
        let adopted = mutation.adopted()[0];
        assert_eq!(
            u64::from_le_bytes(mutation.payload().fixed().try_into().unwrap()),
            adopted.id().get()
        );
        assert_eq!(mutation.rollback().revision(), table.revision());
        table
            .try_install_gc_handle(adopted.id(), GCHandle(0xfeed))
            .unwrap();

        let (restored, collected) = table
            .rollback_mutation(
                ReferenceMutationSource::script(SCRIPT),
                Some(mutation.payload()),
                &patches,
                mutation.rollback(),
            )
            .unwrap();
        assert_eq!(restored, current);
        assert_eq!(collected.len(), 1);
        assert_eq!(collected[0].entry().gc_handle(), GCHandle(0xfeed));
        assert!(table.is_empty());
        assert!(table.create(TYPE_B).unwrap().get() > adopted.id().get());
    }

    #[test]
    fn generalized_zero_node_reference_mutation_still_revises_and_rolls_back() {
        let mut table = new_table();
        let source = table.insert(TYPE_B, payload_b(3)).unwrap();
        let before_revision = table.revision();
        let patches = vec![ReferenceMutationPatch::new(
            "Value".to_owned(),
            3i32.to_le_bytes().to_vec(),
            9i32.to_le_bytes().to_vec(),
        )];
        let mutation = table
            .apply_mutation(
                ReferenceMutationSource::reference(TYPE_B, source),
                None,
                &patches,
                &[],
                None,
            )
            .unwrap();
        assert!(table.revision() > before_revision);
        assert!(mutation.adopted().is_empty());
        assert_eq!(table.get(source).unwrap().fixed(), &9i32.to_le_bytes());

        let (restored, collected) = table
            .rollback_mutation(
                ReferenceMutationSource::reference(TYPE_B, source),
                None,
                &patches,
                mutation.rollback(),
            )
            .unwrap();
        assert!(collected.is_empty());
        assert_eq!(restored.fixed(), &3i32.to_le_bytes());
        assert_eq!(table.get(source).unwrap().fixed(), &3i32.to_le_bytes());
    }

    #[test]
    fn generalized_mutation_remaps_every_dynamic_reference_shape() {
        let mut table = new_table();
        let source = table.insert(TYPE_A, payload_a(Targets::default())).unwrap();
        let empty_collection = 0i32.to_le_bytes().to_vec();
        let direct_local = 1u64.to_le_bytes().to_vec();
        let mut collection_local = 1i32.to_le_bytes().to_vec();
        collection_local.extend_from_slice(&1u64.to_le_bytes());
        let mut aggregate_local = 1i32.to_le_bytes().to_vec();
        aggregate_local.extend_from_slice(&8i32.to_le_bytes());
        aggregate_local.extend_from_slice(&1u64.to_le_bytes());
        let mut lookup_local = 1i32.to_le_bytes().to_vec();
        lookup_local.extend_from_slice(&1i32.to_le_bytes());
        lookup_local.extend_from_slice(b"k");
        lookup_local.extend_from_slice(&8i32.to_le_bytes());
        lookup_local.extend_from_slice(&1u64.to_le_bytes());
        let patches = vec![
            ReferenceMutationPatch::new(
                "Aggregates".to_owned(),
                empty_collection.clone(),
                aggregate_local,
            ),
            ReferenceMutationPatch::new(
                "Array".to_owned(),
                empty_collection.clone(),
                collection_local.clone(),
            ),
            ReferenceMutationPatch::new(
                "List".to_owned(),
                empty_collection.clone(),
                collection_local.clone(),
            ),
            ReferenceMutationPatch::new(
                "Lookup".to_owned(),
                empty_collection.clone(),
                lookup_local,
            ),
            ReferenceMutationPatch::new(
                "Next".to_owned(),
                0u64.to_le_bytes().to_vec(),
                direct_local.clone(),
            ),
            ReferenceMutationPatch::new(
                "Scalar".to_owned(),
                0u64.to_le_bytes().to_vec(),
                direct_local,
            ),
            ReferenceMutationPatch::new("Set".to_owned(), empty_collection, collection_local),
        ];
        let mutation = table
            .apply_mutation(
                ReferenceMutationSource::reference(TYPE_A, source),
                None,
                &patches,
                &[detached_b(11)],
                None,
            )
            .unwrap();
        let target = mutation.adopted()[0].id();
        let entry = table.get(source).unwrap();
        assert_eq!(entry.links().len(), 7);
        assert!(entry.links().iter().all(|link| link.target() == target));

        table
            .rollback_mutation(
                ReferenceMutationSource::reference(TYPE_A, source),
                None,
                &patches,
                mutation.rollback(),
            )
            .unwrap();
        assert!(table
            .get(source)
            .unwrap()
            .links()
            .iter()
            .all(|link| link.target().is_null()));
    }

    #[test]
    fn generalized_mutation_canonicalizes_set_after_local_and_external_remap() {
        let mut table = new_table();
        let external = table.create(TYPE_B).unwrap();
        let source = table.create(TYPE_A).unwrap();
        let mut replacement = 3i32.to_le_bytes().to_vec();
        replacement.extend_from_slice(&1u64.to_le_bytes());
        replacement.extend_from_slice(&1u64.to_le_bytes());
        replacement
            .extend_from_slice(&(DETACHED_REFERENCE_EXTERNAL_FLAG | external.get()).to_le_bytes());
        let patches = vec![ReferenceMutationPatch::new(
            "Set".to_owned(),
            0i32.to_le_bytes().to_vec(),
            replacement,
        )];
        let owner = table.owner();
        let mutation = table
            .apply_mutation(
                ReferenceMutationSource::reference(TYPE_A, source),
                None,
                &patches,
                &[detached_b(3)],
                Some(owner),
            )
            .unwrap();
        let local = mutation.adopted()[0].id();
        let bytes = table.get(source).unwrap().dynamic().get("Set").unwrap();
        assert_eq!(&bytes[0..4], &2i32.to_le_bytes());
        assert_eq!(
            u64::from_le_bytes(bytes[4..12].try_into().unwrap()),
            external.get()
        );
        assert_eq!(
            u64::from_le_bytes(bytes[12..20].try_into().unwrap()),
            local.get()
        );
    }

    #[test]
    fn generalized_mutation_is_strictly_atomic_and_uses_utf16_patch_order() {
        assert_eq!(
            utf16_ordinal_cmp("\u{10000}", "\u{e000}"),
            CmpOrdering::Less
        );
        assert!(matches!(
            validate_mutation_patch_order(&[
                ReferenceMutationPatch::new("\u{e000}".to_owned(), vec![0], vec![0]),
                ReferenceMutationPatch::new("\u{10000}".to_owned(), vec![0], vec![0]),
            ]),
            Err(ReferenceTableError::MutationPatchesOutOfOrder { .. })
        ));

        let mut table = new_table();
        let current = ReferencePayload::new(0u64.to_le_bytes().to_vec(), BTreeMap::new());
        let before_revision = table.revision();
        let stale = vec![ReferenceMutationPatch::new(
            "Root".to_owned(),
            9u64.to_le_bytes().to_vec(),
            1u64.to_le_bytes().to_vec(),
        )];
        assert!(matches!(
            table.apply_mutation(
                ReferenceMutationSource::script(SCRIPT),
                Some(&current),
                &stale,
                &[detached_b(1)],
                None,
            ),
            Err(ReferenceTableError::MutationPatchStale { .. })
        ));
        assert!(table.is_empty());
        assert_eq!(table.revision(), before_revision);

        let other_owner = new_table().owner();
        let valid = vec![ReferenceMutationPatch::new(
            "Root".to_owned(),
            0u64.to_le_bytes().to_vec(),
            1u64.to_le_bytes().to_vec(),
        )];
        assert!(matches!(
            table.apply_mutation(
                ReferenceMutationSource::script(SCRIPT),
                Some(&current),
                &valid,
                &[detached_b(1)],
                Some(other_owner),
            ),
            Err(ReferenceTableError::CrossOwner { .. })
        ));
        assert!(table.is_empty());
    }

    #[test]
    fn generalized_rollback_rejects_changed_or_substituted_patch_bytes() {
        let mut table = new_table();
        let current = ReferencePayload::new(0u64.to_le_bytes().to_vec(), BTreeMap::new());
        let patches = vec![ReferenceMutationPatch::new(
            "Root".to_owned(),
            0u64.to_le_bytes().to_vec(),
            1u64.to_le_bytes().to_vec(),
        )];
        let mutation = table
            .apply_mutation(
                ReferenceMutationSource::script(SCRIPT),
                Some(&current),
                &patches,
                &[detached_b(1)],
                None,
            )
            .unwrap();
        let mut changed = mutation.payload().clone();
        changed.fixed[0..8].copy_from_slice(&0u64.to_le_bytes());
        assert_eq!(
            table
                .rollback_mutation(
                    ReferenceMutationSource::script(SCRIPT),
                    Some(&changed),
                    &patches,
                    mutation.rollback(),
                )
                .unwrap_err(),
            ReferenceTableError::MutationPayloadChanged
        );
        let substituted = vec![ReferenceMutationPatch::new(
            "Root".to_owned(),
            0u64.to_le_bytes().to_vec(),
            (DETACHED_REFERENCE_EXTERNAL_FLAG | mutation.adopted()[0].id().get())
                .to_le_bytes()
                .to_vec(),
        )];
        assert!(matches!(
            table.rollback_mutation(
                ReferenceMutationSource::script(SCRIPT),
                Some(mutation.payload()),
                &substituted,
                mutation.rollback(),
            ),
            Err(ReferenceTableError::MissingExternalReference(_))
        ));
    }

    #[test]
    fn derives_every_edge_from_payload_bytes_with_cycles_and_sharing() {
        let mut table = new_table();
        let mut transaction = table.transaction();
        let a = transaction.create(TYPE_A).unwrap();
        let b = transaction.create(TYPE_B).unwrap();
        transaction
            .replace_payload(
                a,
                payload_a(Targets {
                    fixed: a.get(),
                    scalar: b.get(),
                    array: vec![b.get()],
                    list: vec![b.get(), b.get()],
                    set: vec![b.get()],
                    lookup: vec![("only".to_owned(), b.get())],
                    aggregates: vec![a.get(), b.get()],
                }),
            )
            .unwrap();
        transaction.commit().unwrap();

        let links = table.get(a).unwrap().links();
        assert_eq!(links.len(), 9);
        assert_eq!(links.iter().filter(|link| link.target() == a).count(), 2);
        assert!(links
            .iter()
            .any(|link| link.storage() == ReferenceEdgeStorage::Array));
        assert!(links
            .iter()
            .any(|link| link.storage() == ReferenceEdgeStorage::List));
        assert!(links
            .iter()
            .any(|link| link.storage() == ReferenceEdgeStorage::Set));
        assert!(links
            .iter()
            .any(|link| link.storage() == ReferenceEdgeStorage::DictionaryValue));
        assert!(links.iter().any(|link| matches!(
            link.slot(),
            ReferenceEdgeSlot::Dynamic {
                aggregate_path: Some(path),
                ..
            } if path == "Child"
        )));
    }

    #[test]
    fn replacement_rederives_edges_and_rolls_back_contract_mismatch() {
        let mut table = new_table();
        let a = table.create(TYPE_A).unwrap();
        let b = table.create(TYPE_B).unwrap();
        assert!(matches!(
            table.replace_dynamic_field(a, "Array", collection(&[b.get()])),
            Err(ReferenceTableError::ReferenceMutationRequired { .. })
        ));
        let mut payload = table.get(a).unwrap().payload().clone();
        payload
            .dynamic
            .insert("Array".to_owned(), collection(&[b.get()]));
        table.replace_payload(a, payload).unwrap();
        assert!(table
            .get(a)
            .unwrap()
            .links()
            .iter()
            .any(|link| link.storage() == ReferenceEdgeStorage::Array && link.target() == b));

        let error = table
            .replace_payload(
                a,
                payload_a(Targets {
                    lookup: vec![("wrong".to_owned(), a.get())],
                    ..Targets::default()
                }),
            )
            .unwrap_err();
        assert!(matches!(
            error,
            ReferenceTableError::ContractMismatch { .. }
        ));
        assert!(table
            .get(a)
            .unwrap()
            .links()
            .iter()
            .any(|link| link.storage() == ReferenceEdgeStorage::Array && link.target() == b));
    }

    fn collection(values: &[u64]) -> Vec<u8> {
        let mut bytes = Vec::new();
        push_collection(&mut bytes, values);
        bytes
    }

    #[test]
    fn missing_targets_are_hard_and_failed_insert_is_atomic() {
        let mut table = new_table();
        let error = table
            .insert(
                TYPE_A,
                payload_a(Targets {
                    fixed: 99,
                    ..Targets::default()
                }),
            )
            .unwrap_err();
        assert!(matches!(
            error,
            ReferenceTableError::MissingReferenceTarget { target, .. } if target.get() == 99
        ));
        assert!(table.is_empty());
        assert_eq!(table.create(TYPE_B).unwrap().get(), 1);
    }

    #[test]
    fn transaction_loads_forward_cycle_and_advances_monotonically() {
        let mut table = new_table();
        let id_a = ReferenceId::new(42).unwrap();
        let id_b = ReferenceId::new(77).unwrap();
        let mut transaction = table.transaction();
        transaction
            .insert_loaded(
                id_a,
                TYPE_A,
                payload_a(Targets {
                    fixed: id_b.get(),
                    ..Targets::default()
                }),
            )
            .unwrap();
        transaction
            .insert_loaded(id_b, TYPE_B, payload_b(7))
            .unwrap();
        transaction.commit().unwrap();
        assert_eq!(table.create(TYPE_B).unwrap().get(), 78);
        assert!(matches!(
            table.remove(id_b),
            Err(ReferenceTableError::MissingReferenceTarget { .. })
        ));
        assert!(table.get(id_b).is_some());
    }

    #[test]
    fn rejects_malformed_or_incomplete_payloads_and_high_bit_rids() {
        let mut table = new_table();
        let mut missing = payload_a(Targets::default());
        missing.dynamic.remove("List");
        assert!(matches!(
            table.insert(TYPE_A, missing),
            Err(ReferenceTableError::MissingDynamicField { .. })
        ));

        let mut unexpected = payload_a(Targets::default());
        unexpected.dynamic.insert("Forged".to_owned(), vec![0]);
        assert!(matches!(
            table.insert(TYPE_A, unexpected),
            Err(ReferenceTableError::UnexpectedDynamicField { .. })
        ));

        let mut truncated = payload_a(Targets::default());
        truncated
            .dynamic
            .insert("Array".to_owned(), 1i32.to_le_bytes().to_vec());
        assert!(matches!(
            table.insert(TYPE_A, truncated),
            Err(ReferenceTableError::InvalidDynamicPayload { .. })
        ));

        let high = payload_a(Targets {
            fixed: MAX_REFERENCE_ID + 1,
            ..Targets::default()
        });
        assert!(matches!(
            table.insert(TYPE_A, high),
            Err(ReferenceTableError::ReferenceIdOutOfRange(_))
        ));
    }

    #[test]
    fn script_roots_validate_contracts_and_owner_identity() {
        let mut table = new_table();
        let a = table.create(TYPE_A).unwrap();
        let script_payload = ReferencePayload::new(a.get().to_le_bytes().to_vec(), BTreeMap::new());
        let roots = table
            .roots_from_script_payload(SCRIPT, &script_payload)
            .unwrap();
        assert_eq!(roots, vec![table.root(a).unwrap()]);
        assert!(table.mark(&roots).unwrap().is_reachable(a));
        assert_eq!(
            table
                .resolve_target(
                    SerializedTypeOwnerKind::Script,
                    SCRIPT,
                    "Root",
                    ReferenceFieldRole::Fixed,
                    a,
                )
                .unwrap()
                .unwrap()
                .concrete_type_id(),
            TYPE_A
        );
        assert!(table
            .resolve_target(
                SerializedTypeOwnerKind::Script,
                SCRIPT,
                "Root",
                ReferenceFieldRole::Fixed,
                ReferenceId::NULL,
            )
            .unwrap()
            .is_none());
        assert!(matches!(
            table.resolve_target(
                SerializedTypeOwnerKind::Reference,
                TYPE_A,
                "Lookup",
                ReferenceFieldRole::Dynamic {
                    role: DynamicReferenceRole::Value,
                    aggregate_path: Some("Child".to_owned()),
                },
                a,
            ),
            Err(ReferenceTableError::ContractMismatch { .. })
        ));

        let mut other = new_table();
        let other_id = other.create(TYPE_B).unwrap();
        let other_root = other.root(other_id).unwrap();
        assert!(matches!(
            table.mark(&[other_root]),
            Err(ReferenceTableError::CrossOwner { .. })
        ));

        let missing_payload = ReferencePayload::new(99u64.to_le_bytes().to_vec(), BTreeMap::new());
        assert!(matches!(
            table.roots_from_script_payload(SCRIPT, &missing_payload),
            Err(ReferenceTableError::MissingReferenceTarget { .. })
        ));
    }

    #[test]
    fn mark_sweep_handles_cycles_sharing_and_stale_marks() {
        let mut table = new_table();
        let mut transaction = table.transaction();
        let kept = transaction.create(TYPE_A).unwrap();
        let shared = transaction.create(TYPE_B).unwrap();
        let garbage = transaction.create(TYPE_A).unwrap();
        transaction
            .replace_payload(
                kept,
                payload_a(Targets {
                    fixed: kept.get(),
                    scalar: shared.get(),
                    ..Targets::default()
                }),
            )
            .unwrap();
        transaction
            .replace_payload(
                garbage,
                payload_a(Targets {
                    fixed: garbage.get(),
                    ..Targets::default()
                }),
            )
            .unwrap();
        transaction
            .try_install_gc_handle(garbage, GCHandle(44))
            .unwrap();
        transaction.commit().unwrap();

        let root = table.root(kept).unwrap();
        let mark = table.mark(&[root]).unwrap();
        let collected = table.sweep(mark).unwrap();
        assert_eq!(collected.len(), 1);
        assert_eq!(collected[0].id(), garbage);
        assert_eq!(collected[0].entry().gc_handle(), GCHandle(44));
        assert!(table.get(kept).is_some());
        assert!(table.get(shared).is_some());

        let mark = table.mark(&[root]).unwrap();
        table.try_install_gc_handle(kept, GCHandle(9)).unwrap();
        let payload = table.get(kept).unwrap().payload().clone();
        table.replace_payload(kept, payload).unwrap();
        assert!(matches!(
            table.sweep(mark),
            Err(ReferenceTableError::StaleMark { .. })
        ));
    }

    #[test]
    fn no_op_transaction_preserves_revision_but_handle_change_invalidates() {
        let mut table = new_table();
        let id = table.create(TYPE_B).unwrap();
        let root = table.root(id).unwrap();

        let mark = table.mark(&[root]).unwrap();
        let revision = table.revision();
        table.transaction().commit().unwrap();
        assert_eq!(table.revision(), revision);
        assert!(table.sweep(mark).unwrap().is_empty());

        let mark = table.mark(&[root]).unwrap();
        let revision = table.revision();
        let graph_revision = table.graph_revision();
        let mut transaction = table.transaction();
        transaction.try_install_gc_handle(id, GCHandle(71)).unwrap();
        transaction.commit().unwrap();
        assert_eq!(table.revision(), revision);
        assert!(table.graph_revision() > graph_revision);
        assert!(matches!(
            table.sweep(mark),
            Err(ReferenceTableError::StaleMark { .. })
        ));
    }

    #[test]
    fn entry_revisions_advance_only_for_changed_payload_sections() {
        let mut table = new_table();
        let id = table.insert(TYPE_A, payload_a(Targets::default())).unwrap();
        let initial_table_revision = table.revision();
        let initial = table.get(id).unwrap();
        assert_eq!(initial.owner_revision(), 1);
        assert_eq!(initial.fixed_revision(), 1);
        assert_eq!(initial.dynamic_revision("Array"), Some(1));

        let same = initial.payload().clone();
        table.replace_payload(id, same).unwrap();
        assert_eq!(table.revision(), initial_table_revision);
        let unchanged = table.get(id).unwrap();
        assert_eq!(unchanged.owner_revision(), 1);
        assert_eq!(unchanged.fixed_revision(), 1);
        assert_eq!(unchanged.dynamic_revision("Array"), Some(1));

        let mut changed = unchanged.payload().clone();
        changed.dynamic.insert("Array".to_owned(), collection(&[0]));
        table.replace_payload(id, changed).unwrap();
        let changed = table.get(id).unwrap();
        assert_eq!(changed.owner_revision(), 2);
        assert_eq!(changed.fixed_revision(), 1);
        assert_eq!(changed.dynamic_revision("Array"), Some(2));
        assert_eq!(changed.dynamic_revision("List"), Some(1));
    }

    #[test]
    fn script_packet_layout_signature_goldens() {
        let zero = field_blob(0x100, 0, Vec::new(), Vec::new(), Vec::new());
        let (zero_hash, zero_signature) = script_packet_layout_signature(&zero).unwrap();

        let dynamic = DynamicFieldEntry {
            replication: Default::default(),
            kind: DynamicFieldKind::Dictionary,
            element_tag: 0,
            key_tag: DYNAMIC_TAG_STRING,
            value_tag: DYNAMIC_TAG_AGGREGATE,
            name: "Lookup".to_owned(),
            aliases: vec!["OldLookup".to_owned()],
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: vec![
                AggregateLeaf {
                    path: "Child".to_owned(),
                    tag: FIELD_TAG_REFERENCE_RID,
                    aliases: vec!["OldChild".to_owned()],
                },
                AggregateLeaf {
                    path: "Value".to_owned(),
                    tag: DYNAMIC_TAG_I32,
                    aliases: Vec::new(),
                },
            ],
        };
        let rich = field_blob(
            0x200,
            8,
            vec![FieldEntry {
                replication: Default::default(),
                type_tag: FIELD_TAG_REFERENCE_RID,
                ecs_offset: 0,
                name: "Root".to_owned(),
                aliases: vec!["OldRoot".to_owned()],
            }],
            vec![dynamic],
            vec![DynamicFieldDefault {
                name: "Lookup".to_owned(),
                bytes: (-1i32).to_le_bytes().to_vec(),
            }],
        );
        let (rich_hash, rich_signature) = script_packet_layout_signature(&rich).unwrap();

        assert_eq!(zero_hash, 0x0ad3_ffdb_8c65_6293);
        assert_eq!(
            hex(&zero_signature),
            "1e0000006163616369612d7363726970742d7061636b65742d6c61796f75742d76310000000000010000000000000000000000"
        );
        assert_eq!(rich_hash, 0x4cee_9d3b_1041_6ddf);
        assert_eq!(
            hex(&rich_signature),
            "1e0000006163616369612d7363726970742d7061636b65742d6c61796f75742d76310008000000080000000100000004000000526f6f7414000008000000000000000001000000060000004c6f6f6b757003000d13000000000000000002000000050000004368696c64140500000056616c75650102050000004368696c64"
        );

        let mut excluded_metadata = rich.clone();
        excluded_metadata.type_aliases.push(0x201);
        excluded_metadata.fields[0]
            .aliases
            .push("OlderRoot".to_owned());
        excluded_metadata.dynamic_fields[0]
            .aliases
            .push("OlderLookup".to_owned());
        excluded_metadata.dynamic_defaults[0].bytes = 0i32.to_le_bytes().to_vec();
        assert_eq!(
            script_packet_layout_signature(&excluded_metadata).unwrap(),
            (rich_hash, rich_signature)
        );
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn clone_keeps_rids_and_payloads_but_clears_runtime_ownership() {
        let mut table = new_table();
        let entity = Entity::new(3, 1);
        table.bind_entity(entity).unwrap();
        table.bind_entity(entity).unwrap();
        assert!(matches!(
            table.bind_entity(Entity::new(4, 1)),
            Err(ReferenceTableError::EntityAlreadyBound { .. })
        ));
        let id = table.create(TYPE_B).unwrap();
        assert_ne!(table.revision(), 0);
        assert_eq!(
            table.try_install_gc_handle(id, GCHandle(123)).unwrap(),
            GCHandle(123)
        );
        assert_eq!(
            table.try_install_gc_handle(id, GCHandle(456)).unwrap(),
            GCHandle(123)
        );
        assert!(matches!(
            table.try_install_gc_handle(id, GCHandle(0)),
            Err(ReferenceTableError::NullGcHandle)
        ));
        let mut clone = table.clone();
        assert_eq!(clone.entity(), None);
        assert_eq!(
            clone.get(id).unwrap().payload(),
            table.get(id).unwrap().payload()
        );
        assert_eq!(clone.get(id).unwrap().gc_handle(), GCHandle(0));
        assert_eq!(clone.create(TYPE_B).unwrap().get(), id.get() + 1);
        assert_ne!(clone.owner(), table.owner());
        assert_eq!(table.take_gc_handle(id).unwrap(), GCHandle(123));
        assert_eq!(table.take_gc_handle(id).unwrap(), GCHandle(0));
    }

    #[test]
    fn layout_fingerprint_tracks_shape_and_declared_contract_not_aliases() {
        let original = fixture_metadata();
        let original_schema = FieldMapResource::from_metadata(original.clone()).reference_schema();
        let original_id = original_schema.reference_layout_id(TYPE_A).unwrap();
        assert_ne!(original_id.get(), 0);
        assert_ne!(original_id.get(), TYPE_A);

        let mut alias_only = original.clone();
        alias_only.reference_types[0]
            .field_blob
            .type_aliases
            .push(0xdead);
        alias_only.reference_types[0].field_blob.fields[0]
            .aliases
            .push("OldNext".to_owned());
        alias_only.reference_contracts[0].implementers.reverse();
        let alias_schema = FieldMapResource::from_metadata(alias_only).reference_schema();
        assert_eq!(alias_schema.reference_layout_id(TYPE_A), Some(original_id));
        assert_eq!(
            alias_schema.reference_type_name(0xdead),
            Some("Game.ReferenceA")
        );

        let mut contract_changed = original.clone();
        contract_changed.reference_contracts[0].declared_type = "Game.IOther".to_owned();
        let contract_schema = FieldMapResource::from_metadata(contract_changed).reference_schema();
        assert_ne!(
            contract_schema.reference_layout_id(TYPE_A),
            Some(original_id)
        );

        let mut shape_changed = original;
        shape_changed.reference_types[0].field_blob.fields[0].name = "OtherNext".to_owned();
        let binding = shape_changed
            .reference_bindings
            .iter_mut()
            .find(|binding| {
                binding.owner_kind == SerializedTypeOwnerKind::Reference
                    && binding.field_name == "Next"
            })
            .unwrap();
        binding.field_name = "OtherNext".to_owned();
        let shape_schema = FieldMapResource::from_metadata(shape_changed).reference_schema();
        assert_ne!(shape_schema.reference_layout_id(TYPE_A), Some(original_id));
    }

    #[test]
    fn canonical_network_digest_is_order_independent_and_covers_reference_factories() {
        let original = fixture_metadata();
        let original_digest = FieldMapResource::from_metadata(original.clone())
            .reference_schema()
            .canonical_network_digest()
            .unwrap();

        let mut reordered = original.clone();
        reordered.script_types.reverse();
        reordered.reference_types.reverse();
        reordered.reference_bindings.reverse();
        let last_contract = u16::try_from(reordered.reference_contracts.len() - 1).unwrap();
        for binding in &mut reordered.reference_bindings {
            binding.contract_id.0 = last_contract - binding.contract_id.0;
        }
        reordered.reference_contracts.reverse();
        for contract in &mut reordered.reference_contracts {
            contract.implementers.reverse();
        }
        assert_eq!(
            FieldMapResource::from_metadata(reordered)
                .reference_schema()
                .canonical_network_digest()
                .unwrap(),
            original_digest
        );

        let mut membership_changed = original.clone();
        membership_changed.reference_contracts[0].implementers.pop();
        assert_ne!(
            FieldMapResource::from_metadata(membership_changed)
                .reference_schema()
                .canonical_network_digest()
                .unwrap(),
            original_digest
        );

        let mut factory_changed = original.clone();
        factory_changed.reference_types[1].factory_eligible = false;
        assert_ne!(
            FieldMapResource::from_metadata(factory_changed)
                .reference_schema()
                .canonical_network_digest()
                .unwrap(),
            original_digest
        );

        let mut layout_changed = original;
        layout_changed.reference_types[1].field_blob.fields[0].name = "OtherValue".to_owned();
        let layout_changed =
            crate::field_map::seal_field_map_metadata_layout_fingerprints(layout_changed).unwrap();
        assert_ne!(
            FieldMapResource::from_metadata(layout_changed)
                .reference_schema()
                .canonical_network_digest()
                .unwrap(),
            original_digest
        );
    }

    #[test]
    fn invalid_reference_graphs_cannot_produce_a_network_digest() {
        let mut absent_implementer = fixture_metadata();
        absent_implementer
            .reference_types
            .retain(|entry| entry.field_blob.type_id != TYPE_B);
        assert!(matches!(
            FieldMapResource::from_metadata(absent_implementer)
                .reference_schema()
                .canonical_network_digest(),
            Err(ReferenceTableError::InvalidSchema(message))
                if message.contains("absent concrete type")
        ));

        let mut alias_collision = fixture_metadata();
        alias_collision.reference_types[0]
            .field_blob
            .type_aliases
            .push(0xdead);
        alias_collision.reference_types[1]
            .field_blob
            .type_aliases
            .push(0xdead);
        assert!(matches!(
            FieldMapResource::from_metadata(alias_collision)
                .reference_schema()
                .canonical_network_digest(),
            Err(ReferenceTableError::InvalidSchema(message))
                if message.contains("alias")
        ));

        let mut orphan_binding = fixture_metadata();
        orphan_binding.reference_bindings[0].owner_type_id = 0xffff;
        assert!(matches!(
            FieldMapResource::from_metadata(orphan_binding)
                .reference_schema()
                .canonical_network_digest(),
            Err(ReferenceTableError::InvalidSchema(message))
                if message.contains("absent canonical")
        ));

        let mut duplicate_binding = fixture_metadata();
        duplicate_binding
            .reference_bindings
            .push(duplicate_binding.reference_bindings[0].clone());
        assert!(matches!(
            FieldMapResource::from_metadata(duplicate_binding)
                .reference_schema()
                .canonical_network_digest(),
            Err(ReferenceTableError::InvalidSchema(message))
                if message.contains("repeats a binding")
        ));

        let mut missing_binding = fixture_metadata();
        missing_binding.reference_bindings.retain(|binding| {
            binding.owner_kind != SerializedTypeOwnerKind::Script
                || binding.owner_type_id != SCRIPT
                || binding.field_name != "Root"
        });
        assert!(matches!(
            FieldMapResource::from_metadata(missing_binding)
                .reference_schema()
                .canonical_network_digest(),
            Err(ReferenceTableError::InvalidSchema(message))
                if message.contains("exactly match every RID-bearing field role")
        ));

        let mut duplicate_type = fixture_metadata();
        duplicate_type
            .reference_types
            .push(duplicate_type.reference_types[0].clone());
        assert!(matches!(
            FieldMapResource::from_metadata(duplicate_type)
                .reference_schema()
                .canonical_network_digest(),
            Err(ReferenceTableError::InvalidSchema(message))
                if message.contains("repeats canonical type ID")
        ));

        let mut duplicate_script = fixture_metadata();
        duplicate_script
            .script_types
            .push(duplicate_script.script_types[0].clone());
        assert!(matches!(
            FieldMapResource::from_metadata(duplicate_script)
                .reference_schema()
                .canonical_network_digest(),
            Err(ReferenceTableError::InvalidSchema(message))
                if message.contains("script metadata repeats canonical type ID")
        ));

        let mut script_alias_collision = fixture_metadata();
        let mut second_script = script_alias_collision.script_types[0].clone();
        second_script.type_id = SCRIPT + 1;
        second_script.type_aliases.clear();
        script_alias_collision.script_types[0]
            .type_aliases
            .push(second_script.type_id);
        script_alias_collision.script_types.push(second_script);
        assert!(matches!(
            FieldMapResource::from_metadata(script_alias_collision)
                .reference_schema()
                .canonical_network_digest(),
            Err(ReferenceTableError::InvalidSchema(message))
                if message.contains("also registered as an alias")
        ));
    }

    #[test]
    fn unknown_and_non_factory_concrete_types_are_rejected() {
        let mut metadata = fixture_metadata();
        metadata.reference_types[1].factory_eligible = false;
        let schema = FieldMapResource::from_metadata(metadata).reference_schema();
        let mut table = ScriptReferenceTable::new(schema);
        assert!(matches!(
            table.create(0xffff),
            Err(ReferenceTableError::UnknownConcreteType(0xffff))
        ));
        assert!(matches!(
            table.create(TYPE_B),
            Err(ReferenceTableError::ReferenceTypeNotFactoryEligible { .. })
        ));
    }

    #[test]
    fn dictionary_rid_keys_poison_the_schema() {
        let mut metadata = fixture_metadata();
        let lookup = metadata.reference_types[0]
            .field_blob
            .dynamic_fields
            .iter_mut()
            .find(|field| field.name == "Lookup")
            .unwrap();
        lookup.key_tag = FIELD_TAG_REFERENCE_RID;
        let schema = FieldMapResource::from_metadata(metadata).reference_schema();
        let mut table = ScriptReferenceTable::new(schema);
        assert!(matches!(
            table.create(TYPE_A),
            Err(ReferenceTableError::InvalidSchema(message)) if message.contains("RID dictionary key")
        ));
    }

    #[test]
    fn owner_payload_role_surface_rejects_rid_dictionary_keys() {
        let mut metadata = fixture_metadata();
        metadata.script_types[0]
            .dynamic_fields
            .push(DynamicFieldEntry {
                replication: Default::default(),
                kind: DynamicFieldKind::Dictionary,
                element_tag: 0,
                key_tag: FIELD_TAG_REFERENCE_RID,
                value_tag: DYNAMIC_TAG_I32,
                name: "BadKeys".to_owned(),
                aliases: Vec::new(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            });
        metadata.script_types[0]
            .dynamic_defaults
            .push(DynamicFieldDefault {
                name: "BadKeys".to_owned(),
                bytes: 0i32.to_le_bytes().to_vec(),
            });
        let schema = FieldMapResource::from_metadata(metadata).reference_schema();
        let payload = ReferencePayload::new(
            vec![0; 8],
            BTreeMap::from([("BadKeys".to_owned(), 0i32.to_le_bytes().to_vec())]),
        );
        let error = schema
            .owner_payload_reference_roles(SerializedTypeOwnerKind::Script, SCRIPT, &payload)
            .unwrap_err();
        assert!(
            matches!(
                &error,
                ReferenceTableError::InvalidSchema(message)
                    if message.contains("RID dictionary key")
            ),
            "{error:?}"
        );
    }

    #[test]
    fn layout_signature_registry_rejects_zero_and_distinct_collisions() {
        let mut signatures = HashMap::new();
        assert!(
            record_layout_signature(&mut signatures, ReferenceLayoutId(0), vec![1], "Zero")
                .is_err()
        );
        record_layout_signature(&mut signatures, ReferenceLayoutId(7), vec![1], "First").unwrap();
        record_layout_signature(&mut signatures, ReferenceLayoutId(7), vec![1], "Same").unwrap();
        assert!(record_layout_signature(
            &mut signatures,
            ReferenceLayoutId(7),
            vec![2],
            "Collision"
        )
        .is_err());
    }

    #[test]
    fn maximum_rid_allocates_once_then_exhausts_without_reuse() {
        let mut table = new_table();
        table.next_id = MAX_REFERENCE_ID;
        let id = table.create(TYPE_B).unwrap();
        assert_eq!(id.get(), MAX_REFERENCE_ID);
        assert!(matches!(
            table.create(TYPE_B),
            Err(ReferenceTableError::ReferenceIdExhausted)
        ));
        table.remove(id).unwrap();
        assert!(matches!(
            table.create(TYPE_B),
            Err(ReferenceTableError::ReferenceIdExhausted)
        ));
    }

    #[test]
    fn registration_uses_clone_glue_and_is_idempotent() {
        let mut world = World::new();
        let first = ScriptReferenceTable::register(&mut world);
        let second = ScriptReferenceTable::register(&mut world);
        assert_eq!(first, second);
    }
}
