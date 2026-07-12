//! Loader for `field_map.bin` -- the binary metadata emitted by the
//! post-build FieldScanner. Each entry describes a script type's ECS-backed
//! serialized field blob layout, which is used at engine startup to register
//! the corresponding `ComponentTypeId` in the ECS.
//!
//! The implementation is split by concern into focused submodules; this
//! entrypoint only wires them together and re-exports the public surface so
//! every external caller of `field_map::*` compiles unchanged.
//!
//! - [`types`]: value types, tag constants, format version, `u64`<->TOML helpers.
//! - [`container`]: the `ACSF` header + blob-table parser (`load`/`parse_field_map`).
//! - [`fixed_blob`]: fixed-layout blob <-> TOML (`blob_to_toml`/`toml_to_blob`).
//! - [`dynamic_field`]: variable-size field wire format <-> TOML.
//! - [`array_element`]: in-place element access over the array/list payload.
//! - [`hash_collection`]: indexed dictionary/hash-set payload access.
//! - [`cursor`]: little-endian byte-cursor primitives.
//! - [`resource`]: the ECS `FieldMapResource` world resource.

#[path = "field_map/alias_normalization.rs"]
mod alias_normalization;
#[path = "field_map/array_element.rs"]
mod array_element;
#[path = "field_map/container.rs"]
mod container;
#[path = "field_map/cursor.rs"]
mod cursor;
#[path = "field_map/dynamic_field.rs"]
mod dynamic_field;
#[path = "field_map/fixed_blob.rs"]
mod fixed_blob;
#[path = "field_map/hash_collection.rs"]
mod hash_collection;
#[path = "field_map/resource.rs"]
mod resource;
#[path = "field_map/types.rs"]
mod types;

#[cfg(test)]
#[path = "field_map/tests.rs"]
mod tests;

pub use types::{
    AggregateLeaf, DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind, DynamicReferenceRole,
    FieldBlobEntry, FieldEntry, FieldMapMetadata, ReferenceBinding, ReferenceContract,
    ReferenceContractId, ReferenceFieldRole, ReferenceImplementer, ReferenceTypeEntry,
    SerializedTypeOwnerKind, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR,
    DYNAMIC_TAG_F32, DYNAMIC_TAG_F64, DYNAMIC_TAG_I16, DYNAMIC_TAG_I32, DYNAMIC_TAG_I64,
    DYNAMIC_TAG_I8, DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_STRING, DYNAMIC_TAG_U16, DYNAMIC_TAG_U32,
    DYNAMIC_TAG_U64, DYNAMIC_TAG_U8, DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3, DYNAMIC_TAG_VECTOR4,
    FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF, FIELD_TAG_REFERENCE_RID, MAX_REFERENCE_RID, VERSION,
};

pub use container::{load_field_map, parse_field_map};

pub use alias_normalization::canonicalize_authored_script_table;

pub use fixed_blob::{apply_toml_to_blob, blob_to_toml, toml_to_blob, try_apply_toml_to_blob};

pub use dynamic_field::{
    dynamic_binary_to_toml, dynamic_toml_to_binary, remap_dynamic_node_refs,
    validate_dynamic_field_payload, validate_dynamic_role_payload,
};

pub use hash_collection::{DictionaryUpsertOutcome, HashCollectionError};

pub(crate) use hash_collection::{
    build_hash_collection_index, validate_standalone, HashCollectionIndex, HashCollectionSpec,
};

pub use array_element::{
    array_get_element, array_get_element_slice, array_insert_element, array_len,
    array_remove_element, array_set_element, element_fixed_size,
};

pub use resource::{load_named_field_map, parse_named_field_map, FieldMapResource};
