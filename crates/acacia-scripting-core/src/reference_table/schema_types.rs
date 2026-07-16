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
