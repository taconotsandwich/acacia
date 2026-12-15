use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::field_map::{
    FieldBlobEntry, ReferenceFieldRole, canonicalize_authored_script_table, dynamic_value_to_binary,
    try_apply_value_table_to_blob,
};

use super::GCHandle;
use super::mutation::ReferenceEntry;
use super::schema_types::ReferenceRoleContract;
use super::table_tail::ReferenceTableError;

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

    pub const fn value(self) -> u64 {
        self.0
    }

    pub const fn is_null(self) -> bool {
        self.0 == 0
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ReferenceOwnerId(pub(super) u64);

impl ReferenceOwnerId {
    pub fn new(value: u64) -> Result<Self, ReferenceTableError> {
        if value == 0 {
            return Err(ReferenceTableError::NullReferenceOwnerId);
        }
        Ok(Self(value))
    }

    pub const fn value(self) -> u64 {
        self.0
    }
}

pub(super) fn mint_reference_owner_id() -> ReferenceOwnerId {
    let value = NEXT_REFERENCE_OWNER_ID
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
            current.checked_add(1).filter(|next| *next != 0)
        })
        .expect("reference table owner ID space exhausted");
    ReferenceOwnerId(value)
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ReferenceLayoutId(pub(super) u64);

impl ReferenceLayoutId {
    pub const fn value(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[repr(transparent)]
pub struct ReferenceSchemaDigest(pub(super) u128);

impl ReferenceSchemaDigest {
    pub const fn new(value: u128) -> Self {
        Self(value)
    }

    pub const fn value(self) -> u128 {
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
    pub(super) slot: ReferenceEdgeSlot,
    pub(super) storage: ReferenceEdgeStorage,
    pub(super) target: ReferenceId,
    pub(super) contract_id: usize,
    pub(super) byte_offset: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReferencePayloadRole {
    pub(super) link: ReferenceLink,
    pub(super) contract: ReferenceRoleContract,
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
    pub(super) field_name: String,
    pub(super) role: ReferenceFieldRole,
    pub(super) contract: ReferenceRoleContract,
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
    Reference { id: ReferenceId, concrete_type_id: u64 },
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
    pub(super) concrete_type_id: u64,
    pub(super) layout_id: ReferenceLayoutId,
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
    pub(super) owner: ReferenceOwnerId,
    pub(super) id: ReferenceId,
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
    pub(super) owner: ReferenceOwnerId,
    pub(super) revision: u64,
    pub(super) reachable: BTreeSet<ReferenceId>,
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
    pub(super) id: ReferenceId,
    pub(super) entry: ReferenceEntry,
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
    pub(super) id: ReferenceId,
    pub(super) concrete_type_id: u64,
    pub(super) layout_id: ReferenceLayoutId,
    pub(super) gc_handle: GCHandle,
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
    pub(super) fixed: Vec<u8>,
    pub(super) dynamic: BTreeMap<String, Vec<u8>>,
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

#[derive(Debug, thiserror::Error)]
pub enum OwnerPayloadEncodeError {
    #[error(transparent)]
    Normalization(#[from] crate::field_map::AuthoredNormalizationError),
    #[error(transparent)]
    FixedBlob(#[from] crate::field_map::FixedBlobApplyError),
    #[error("field {field:?} has invalid dynamic payload")]
    InvalidDynamicPayload { field: String },
    #[error("field {field:?} has no declaration default")]
    MissingDynamicDefault { field: String },
}

pub fn encode_owner_payload_from_value(
    layout: &FieldBlobEntry,
    table: &acacia_binary::Table,
) -> Result<ReferencePayload, OwnerPayloadEncodeError> {
    let table = &canonicalize_authored_script_table(table, layout)?;
    let mut fixed = layout.default_blob.clone();
    try_apply_value_table_to_blob(table, &layout.fields, &mut fixed)?;
    let mut dynamic = BTreeMap::new();
    for field in &layout.dynamic_fields {
        let bytes = match owner_table_value(table, &field.name) {
            Some(value) => {
                dynamic_value_to_binary(value, field).ok_or_else(|| OwnerPayloadEncodeError::InvalidDynamicPayload {
                    field: field.name.clone(),
                })?
            }
            None => layout
                .dynamic_defaults
                .iter()
                .find(|default| default.name == field.name)
                .map(|default| default.bytes.clone())
                .ok_or_else(|| OwnerPayloadEncodeError::MissingDynamicDefault {
                    field: field.name.clone(),
                })?,
        };
        dynamic.insert(field.name.clone(), bytes);
    }
    Ok(ReferencePayload::new(fixed, dynamic))
}

fn owner_table_value<'a>(table: &'a acacia_binary::Table, path: &str) -> Option<&'a acacia_binary::Value> {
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
