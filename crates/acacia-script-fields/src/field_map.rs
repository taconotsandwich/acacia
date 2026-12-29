//! Loader for the strict `field_map.bin` metadata emitted from shipped woven
//! IL. Each entry describes a script type's ECS-backed serialized field blob
//! layout and its canonical layout fingerprint.
//!
//! The implementation is split by concern into focused submodules; this
//! entrypoint wires them together and defines the public field-map surface.
//!
//! - [`types`]: value types, tag constants, format version, and `u64` helpers.
//! - [`container`]: the `ACSF` header + blob-table parser (`load`/`parse_field_map`).
//! - [`fixed_blob`]: fixed-layout blob <-> Acacia values.
//! - [`dynamic_field`]: variable-size field wire format <-> Acacia values.
//! - [`array_element`]: in-place element access over the array/list payload.
//! - [`hash_collection`]: indexed dictionary/hash-set payload access.
//! - [`cursor`]: little-endian byte-cursor primitives.
//! - [`resource`]: the ECS `FieldMapResource` world resource.

#[cfg(feature = "managed-data")]
mod array_element;
#[cfg(feature = "managed-data")]
mod authored_normalization;
#[cfg(feature = "managed-data")]
mod container;
#[cfg(feature = "managed-data")]
mod cursor;
#[cfg(feature = "managed-data")]
mod dynamic_field;
#[cfg(feature = "managed-data")]
pub mod field_ids;
#[cfg(feature = "managed-data")]
mod fixed_blob;
#[cfg(feature = "managed-data")]
mod hash_collection;
#[cfg(feature = "managed-data")]
mod live;
#[cfg(feature = "managed-data")]
pub mod reflection;
#[cfg(feature = "managed-data")]
mod resource;
#[cfg(feature = "managed-data")]
mod types;

#[cfg(all(test, feature = "managed-data"))]
#[path = "tests/field_map/mod.rs"]
mod tests;

use alloc::string::String;

#[cfg(feature = "managed-data")]
pub use array_element::{
    array_get_element, array_get_element_slice, array_insert_element, array_len, array_remove_element,
    array_set_element, element_fixed_size,
};
#[cfg(feature = "managed-data")]
pub use authored_normalization::{AuthoredNormalizationError, canonicalize_authored_script_table};
#[cfg(feature = "managed-data")]
pub use container::{load_field_map, parse_field_map};
#[cfg(feature = "managed-data")]
pub use dynamic_field::aggregate::remap_dynamic_node_refs;
#[cfg(feature = "managed-data")]
pub use dynamic_field::conversion::{dynamic_binary_to_value, dynamic_value_to_binary};
#[cfg(feature = "managed-data")]
pub use dynamic_field::validation::{validate_dynamic_field_payload, validate_dynamic_role_payload};
#[cfg(feature = "managed-data")]
pub use fixed_blob::{
    FixedBlobApplyError, apply_value_table_to_blob, blob_to_value_table, try_apply_value_table_to_blob,
    value_table_to_blob,
};
#[cfg(feature = "managed-data")]
pub(crate) use hash_collection::index::{build_hash_collection_index, validate_standalone};
#[cfg(feature = "managed-data")]
pub use hash_collection::{DictionaryUpsertOutcome, HashCollectionError};
#[cfg(feature = "managed-data")]
pub(crate) use hash_collection::{HashCollectionIndex, HashCollectionSpec};
#[cfg(feature = "managed-data")]
pub use live::dynamic::live_dynamic_value_to_binary;
#[cfg(feature = "managed-data")]
pub use live::{
    LiveAggregateLeafType, LiveFieldFallback, LiveFieldType, LiveRoleType, LiveScriptFieldTypes,
    apply_live_value_table_to_blob, scalar_tag_name,
};
#[cfg(feature = "managed-data")]
pub use reflection::FieldMapLayoutError;
#[cfg(feature = "managed-data")]
pub use resource::FieldMapResource;
#[cfg(feature = "managed-data")]
pub use resource::loading::{load_named_field_map, parse_named_field_map};
#[cfg(feature = "managed-data")]
pub use resource::lookup::{FieldMapLookupError, FieldMapMetadataError};
#[cfg(feature = "managed-data")]
pub use types::{
    AggregateLeaf, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32, DYNAMIC_TAG_F64,
    DYNAMIC_TAG_I8, DYNAMIC_TAG_I16, DYNAMIC_TAG_I32, DYNAMIC_TAG_I64, DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_STRING,
    DYNAMIC_TAG_U8, DYNAMIC_TAG_U16, DYNAMIC_TAG_U32, DYNAMIC_TAG_U64, DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3,
    DYNAMIC_TAG_VECTOR4, DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind, DynamicReferenceRole,
    FIELD_MAP_VERSION, FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF, FIELD_TAG_REFERENCE_RID, FieldBlobEntry, FieldEntry,
    FieldMapMetadata, MAX_REFERENCE_RID, ReferenceBinding, ReferenceContract, ReferenceContractId, ReferenceFieldRole,
    ReferenceImplementer, ReferenceTypeEntry, ReplicationPolicy, SerializedTypeOwnerKind,
};

pub const BEHAVIOR_MANIFEST_SCHEMA: u64 = 0;

/// One refused script type, carrying the validation text that refused it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QuarantinedScript {
    pub name: String,
    pub reason: String,
}

impl QuarantinedScript {
    pub fn new(name: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            reason: reason.into(),
        }
    }
}
