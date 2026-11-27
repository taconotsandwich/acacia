use std::cmp::Ordering as CmpOrdering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::world::World;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::field_map::{
    AggregateLeaf, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32,
    DYNAMIC_TAG_F64, DYNAMIC_TAG_I8, DYNAMIC_TAG_I16, DYNAMIC_TAG_I32, DYNAMIC_TAG_I64,
    DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_STRING, DYNAMIC_TAG_U8, DYNAMIC_TAG_U16, DYNAMIC_TAG_U32,
    DYNAMIC_TAG_U64, DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3, DYNAMIC_TAG_VECTOR4,
    DynamicFieldEntry, DynamicFieldKind, DynamicReferenceRole, FIELD_TAG_ASSET_REF,
    FIELD_TAG_NODE_REF, FIELD_TAG_REFERENCE_RID, FieldBlobEntry, FieldMapResource,
    ReferenceFieldRole, SerializedTypeOwnerKind, array_get_element_slice,
    canonicalize_authored_script_table, dynamic_value_to_binary, element_fixed_size,
    try_apply_value_table_to_blob, validate_dynamic_field_payload,
};
/// Opaque handle to a managed object on the C# GC heap.
#[cfg(feature = "managed-data")]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct GCHandle(pub u64);

mod network;
pub use network::*;

::std::include!("reference_table/types.rs");
::std::include!("reference_table/mutation.rs");
::std::include!("reference_table/schema_types.rs");
::std::include!("reference_table/schema_api.rs");
::std::include!("reference_table/schema_network.rs");
::std::include!("reference_table/schema_internal.rs");
::std::include!("reference_table/schema_validation.rs");
::std::include!("reference_table/schema_graph.rs");
::std::include!("reference_table/fingerprints.rs");
::std::include!("reference_table/payload.rs");
::std::include!("reference_table/utilities.rs");
::std::include!("reference_table/table_types.rs");
::std::include!("reference_table/table_api.rs");
::std::include!("reference_table/table_ops.rs");
::std::include!("reference_table/table_staging.rs");
::std::include!("reference_table/table_tail.rs");

#[cfg(test)]
#[path = "tests/reference_table/mod.rs"]
mod tests;
