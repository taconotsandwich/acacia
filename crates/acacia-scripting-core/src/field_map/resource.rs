//! The ECS world resource that holds every loaded [`FieldBlobEntry`], indexed
//! both by type id and by script type name for the script-attach path.

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use crate::reference_table::{script_packet_layout_fingerprint, ReferenceSchema};
use crate::script_packet::revision::DeterministicFieldIds;

use super::container::parse_field_map;
use super::types::{
    FieldBlobEntry, FieldMapMetadata, ReferenceBinding, ReferenceContract, ReferenceContractId,
    ReferenceTypeEntry,
};
#[cfg(test)]
use super::types::{ReferenceFieldRole, SerializedTypeOwnerKind};

static NEXT_FIELD_MAP_INSTANCE_ID: AtomicU64 = AtomicU64::new(1);

fn mint_field_map_instance_id() -> u64 {
    NEXT_FIELD_MAP_INSTANCE_ID
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
            current.checked_add(1)
        })
        .expect("field-map instance identity space exhausted")
}

/// World resource storing loaded field map data for all registered script types.
///
/// Populated during engine init by loading `field_map.bin`. Used by the script
/// attach logic to convert `PendingScriptFields` TOML data into field blobs.
pub struct FieldMapResource {
    instance_id: u64,
    /// Maps script type ID (xxHash64) to field blob entry.
    entries: HashMap<u64, FieldBlobEntry>,
    /// Maps historical type IDs to the canonical entry ID.
    alias_to_id: HashMap<u64, u64>,
    /// Maps script type name to type ID for name-based lookup.
    name_to_id: HashMap<String, u64>,
    /// True when names came from a validated behavior-manifest pair. Once
    /// sealed, runtime registration cannot rewrite or extend this table.
    canonical_names_sealed: bool,
    reference_types: BTreeMap<u64, ReferenceTypeEntry>,
    reference_alias_to_id: HashMap<u64, u64>,
    reference_name_to_id: HashMap<String, u64>,
    reference_contracts: Vec<ReferenceContract>,
    reference_bindings: Vec<ReferenceBinding>,
    reference_schema: Arc<ReferenceSchema>,
    script_packet_layout_ids: HashMap<u64, u64>,
    script_packet_fields: HashMap<u64, DeterministicFieldIds>,
    reference_packet_fields: HashMap<u64, DeterministicFieldIds>,
    script_metadata_error: Option<String>,
    reference_metadata_error: Option<String>,
    script_packet_metadata_error: Option<String>,
    script_packet_metadata_build_count: usize,
}

include!("resource/metadata.rs");
include!("resource/lookup.rs");
include!("resource/registration.rs");
include!("resource/loading.rs");
