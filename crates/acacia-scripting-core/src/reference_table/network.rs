use std::collections::{BTreeMap, VecDeque};
use std::mem::size_of;

use thiserror::Error;

use super::{
    AdoptedReference, DetachedReferenceNode, ReferenceEdgeSlot, ReferenceId, ReferencePayload,
    ReferenceSchema, ReferenceTableError, ReferenceTableTransaction, ScriptReferenceTable,
    canonicalize_remapped_set, detached_dynamic_rid_offsets, fixed_field_wire_size, remap_rid_at,
    validate_dynamic_field_payload,
};
use crate::field_map::SerializedTypeOwnerKind;

include!("network/field.rs");
include!("network/graph.rs");
include!("network/table.rs");
include!("network/wire.rs");
include!("network/errors.rs");
#[cfg(test)]
#[path = "../tests/reference_table/network/mod.rs"]
mod tests;
