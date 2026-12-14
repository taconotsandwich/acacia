use std::collections::{BTreeMap, HashMap};

use crate::field_map::{FieldBlobEntry, ReferenceFieldRole, SerializedTypeOwnerKind};

use super::types::ReferenceImplementation;
use super::types::ReferenceLayoutId;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReferenceRoleContract {
    pub(super) declared_type: String,
    pub(super) implementations: BTreeMap<u64, ReferenceImplementation>,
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
pub(super) struct ReferenceBindingKey {
    pub(super) owner_kind: SerializedTypeOwnerKind,
    pub(super) owner_type_id: u64,
    pub(super) field_name: String,
    pub(super) role: ReferenceFieldRole,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ReferenceTypeLayout {
    pub(super) canonical_type_id: u64,
    pub(super) layout_id: ReferenceLayoutId,
    pub(super) canonical_signature: Vec<u8>,
    pub(super) full_name: String,
    pub(super) factory_eligible: bool,
    pub(super) field_blob: FieldBlobEntry,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReferenceSchema {
    pub(super) owner_layouts: HashMap<(SerializedTypeOwnerKind, u64), FieldBlobEntry>,
    pub(super) reference_layouts: BTreeMap<u64, ReferenceTypeLayout>,
    pub(super) contracts: Vec<ReferenceRoleContract>,
    pub(super) bindings: HashMap<ReferenceBindingKey, usize>,
    pub(super) build_error: Option<String>,
}
