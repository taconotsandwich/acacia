//! Field-map value types, tag constants, the format version, and the small
//! `u64`<->TOML conversion helpers shared by both the fixed-field and
//! dynamic-field wire formats.

use std::io;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReplicationPolicy {
    pub replicated: bool,
    pub predict: bool,
}

impl ReplicationPolicy {
    pub const NONE: Self = Self {
        replicated: false,
        predict: false,
    };

    pub const fn replicated(predict: bool) -> Self {
        Self {
            replicated: true,
            predict,
        }
    }

    pub const fn wire_bits(self) -> u8 {
        (self.replicated as u8) | ((self.predict as u8) << 1)
    }

    pub(crate) fn from_wire_bits(bits: u8) -> io::Result<Self> {
        if bits & !0b11 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("replication policy contains reserved bits: {bits:#04x}"),
            ));
        }
        let policy = Self {
            replicated: bits & 1 != 0,
            predict: bits & 2 != 0,
        };
        if policy.predict && !policy.replicated {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "prediction requires replication",
            ));
        }
        Ok(policy)
    }
}

/// One field inside a field blob.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldEntry {
    /// Type tag (0=f32, 1=i32, 2=bool/u8, 3=f64, 4=i64, 5=i16, 6=u32, 7=u64,
    /// 8=vec2, 9=vec3, 10=vec4, 11=quat, 12=u8, 14=i8, 15=u16,
    /// 16=char/u16, 17=asset ref UUID bytes, 18=node/component ref UUID bytes,
    /// 20=serialized-reference RID/u64).
    pub type_tag: u8,
    pub replication: ReplicationPolicy,
    /// Byte offset of this field within the blob.
    pub ecs_offset: u16,
    /// Original C# field name.
    pub name: String,
    /// Historical authored paths accepted when loading older data.
    pub aliases: Vec<String>,
}

/// Variable-size serialized field kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DynamicFieldKind {
    Scalar = 0,
    Array = 1,
    List = 2,
    Dictionary = 3,
    Set = 4,
}

impl DynamicFieldKind {
    pub(crate) fn from_u8(value: u8) -> io::Result<Self> {
        match value {
            0 => Ok(Self::Scalar),
            1 => Ok(Self::Array),
            2 => Ok(Self::List),
            3 => Ok(Self::Dictionary),
            4 => Ok(Self::Set),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("unsupported dynamic field kind: {value}"),
            )),
        }
    }
}

pub const DYNAMIC_TAG_F32: u8 = 0;
pub const DYNAMIC_TAG_I32: u8 = 1;
pub const DYNAMIC_TAG_BOOL: u8 = 2;
pub const DYNAMIC_TAG_F64: u8 = 3;
pub const DYNAMIC_TAG_I64: u8 = 4;
pub const DYNAMIC_TAG_I16: u8 = 5;
pub const DYNAMIC_TAG_U32: u8 = 6;
pub const DYNAMIC_TAG_U64: u8 = 7;
pub const DYNAMIC_TAG_VECTOR2: u8 = 8;
pub const DYNAMIC_TAG_VECTOR3: u8 = 9;
pub const DYNAMIC_TAG_VECTOR4: u8 = 10;
pub const DYNAMIC_TAG_QUATERNION: u8 = 11;
pub const DYNAMIC_TAG_U8: u8 = 12;
pub const DYNAMIC_TAG_STRING: u8 = 13;
pub const DYNAMIC_TAG_I8: u8 = 14;
pub const DYNAMIC_TAG_U16: u8 = 15;
pub const DYNAMIC_TAG_CHAR: u8 = 16;

pub const FIELD_TAG_ASSET_REF: u8 = 17;

/// A 16-byte UUID identifying a world reference — the target node's authoring
/// NodeId (node ref) or the owning node's authoring NodeId (component ref).
///
/// Unlike [`FIELD_TAG_ASSET_REF`] (whose AssetId is stable across instantiation),
/// a node ref's stored UUID is rewritten during `instantiate_node_file` to the
/// freshly-spawned node's NodeId so the reference resolves inside the new
/// instance. The blob<->TOML conversion is otherwise identical to asset refs:
/// the 16 raw UUID bytes in `Uuid::as_bytes()` (RFC-4122 field) order <-> a UUID
/// string. The managed side reads and writes the same order via
/// `UuidConvert.FromBigEndian`/`ToBigEndian`.
pub const FIELD_TAG_NODE_REF: u8 = 18;

/// An entity-local serialized-reference ID. Zero is null and the high bit is
/// reserved so RIDs always have an exact signed TOML integer representation.
pub const FIELD_TAG_REFERENCE_RID: u8 = 20;
pub const MAX_REFERENCE_RID: u64 = i64::MAX as u64;

/// A recursively-flattened leaf inside a serializable aggregate collection
/// element, dictionary key/value, or dynamic scalar. Paths are relative to the
/// aggregate root and use canonical dotted member names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AggregateLeaf {
    pub path: String,
    pub tag: u8,
    /// Historical relative paths accepted for this aggregate leaf.
    pub aliases: Vec<String>,
}

/// One concrete, factory-eligible implementation accepted by a reference
/// contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceImplementer {
    pub full_name: String,
    pub type_id: u64,
}

/// Closed implementer set for one declared class or interface reference type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceContract {
    pub declared_type: String,
    pub implementers: Vec<ReferenceImplementer>,
}

/// Stable index into [`FieldMapMetadata::reference_contracts`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ReferenceContractId(pub u16);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DynamicReferenceRole {
    Element,
    Value,
}

/// Location of a RID-bearing serialized role inside one field layout.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ReferenceFieldRole {
    Fixed,
    Dynamic {
        role: DynamicReferenceRole,
        aggregate_path: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SerializedTypeOwnerKind {
    Script,
    Reference,
}

/// Associates one RID-bearing role with its normalized contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceBinding {
    pub owner_kind: SerializedTypeOwnerKind,
    pub owner_type_id: u64,
    pub field_name: String,
    pub role: ReferenceFieldRole,
    pub contract_id: ReferenceContractId,
}

/// Variable-width serializable aggregate. Its standalone wire is an `i32`
/// body length followed by scalar leaf encodings in the associated layout's
/// order.
pub const DYNAMIC_TAG_AGGREGATE: u8 = 19;

/// One variable-size field stored in `DynamicScriptFields`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DynamicFieldEntry {
    pub kind: DynamicFieldKind,
    pub replication: ReplicationPolicy,
    /// Element tag for arrays/lists/sets, otherwise 0.
    pub element_tag: u8,
    /// Key tag for dictionaries, otherwise 0.
    pub key_tag: u8,
    /// Scalar tag for scalar fields, value tag for dictionaries, otherwise 0.
    pub value_tag: u8,
    /// Original C# field name.
    pub name: String,
    /// Historical authored paths accepted when loading older data.
    pub aliases: Vec<String>,
    /// Flattened aggregate layout when `element_tag == DYNAMIC_TAG_AGGREGATE`.
    pub element_layout: Vec<AggregateLeaf>,
    /// Flattened aggregate layout when `key_tag == DYNAMIC_TAG_AGGREGATE`.
    pub key_layout: Vec<AggregateLeaf>,
    /// Flattened aggregate layout when `value_tag == DYNAMIC_TAG_AGGREGATE`.
    pub value_layout: Vec<AggregateLeaf>,
}

impl DynamicFieldEntry {
    pub fn contains_reference_rid(&self) -> bool {
        fn role_contains(tag: u8, layout: &[AggregateLeaf]) -> bool {
            tag == FIELD_TAG_REFERENCE_RID
                || (tag == DYNAMIC_TAG_AGGREGATE
                    && layout
                        .iter()
                        .any(|leaf| leaf.tag == FIELD_TAG_REFERENCE_RID))
        }

        match self.kind {
            DynamicFieldKind::Scalar => role_contains(self.value_tag, &self.value_layout),
            DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => {
                role_contains(self.element_tag, &self.element_layout)
            }
            DynamicFieldKind::Dictionary => {
                role_contains(self.key_tag, &self.key_layout)
                    || role_contains(self.value_tag, &self.value_layout)
            }
        }
    }
}

/// Encoded declaration default for one variable-size field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DynamicFieldDefault {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// Metadata for one script type's field blob.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldBlobEntry {
    /// xxHash64 of the fully-qualified type name.
    pub type_id: u64,
    /// Canonical packet/reference layout fingerprint shipped by the weaver.
    pub layout_fingerprint: u64,
    /// Canonical multiplayer schema identity, or zero when this owner has no replicated fields.
    pub network_schema_id: u64,
    /// xxHash64 IDs of historical fully-qualified type names.
    pub type_aliases: Vec<u64>,
    /// Total blob size in bytes (including padding).
    pub blob_size: u32,
    /// Blob alignment in bytes.
    pub blob_alignment: u32,
    /// Per-field metadata.
    pub fields: Vec<FieldEntry>,
    /// Variable-size serialized fields for this script type.
    pub dynamic_fields: Vec<DynamicFieldEntry>,
    /// Fixed-field blob populated from C# declaration defaults.
    pub default_blob: Vec<u8>,
    /// Variable-size field payloads populated from C# declaration defaults.
    pub dynamic_defaults: Vec<DynamicFieldDefault>,
}

/// Serializable layout for one concrete class that can live in an entity's
/// reference table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceTypeEntry {
    pub full_name: String,
    pub factory_eligible: bool,
    pub field_blob: FieldBlobEntry,
}

/// Complete versioned field-map document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldMapMetadata {
    pub script_types: Vec<FieldBlobEntry>,
    pub reference_types: Vec<ReferenceTypeEntry>,
    pub reference_contracts: Vec<ReferenceContract>,
    pub reference_bindings: Vec<ReferenceBinding>,
}

impl FieldMapMetadata {
    pub fn reference_contract(&self, id: ReferenceContractId) -> Option<&ReferenceContract> {
        self.reference_contracts.get(usize::from(id.0))
    }

    pub fn reference_type_by_id(&self, type_id: u64) -> Option<&ReferenceTypeEntry> {
        self.reference_types.iter().find(|entry| {
            entry.field_blob.type_id == type_id || entry.field_blob.type_aliases.contains(&type_id)
        })
    }
}

pub const VERSION: u16 = 8;

pub(crate) fn u64_to_toml(value: u64) -> toml::Value {
    match i64::try_from(value) {
        Ok(value) => toml::Value::Integer(value),
        Err(_) => toml::Value::String(value.to_string()),
    }
}

pub(crate) fn toml_to_u64(value: &toml::Value) -> Option<u64> {
    if let Some(value) = value.as_integer() {
        return u64::try_from(value).ok();
    }
    value.as_str()?.parse::<u64>().ok()
}
