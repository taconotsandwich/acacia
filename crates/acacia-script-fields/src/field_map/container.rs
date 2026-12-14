//! `field_map.bin` container: the versioned header (`ACSF` magic + version)
//! and the per-type blob table that the Weaver emits with the woven assembly. Parsing
//! yields the complete [`FieldMapMetadata`] document registered at engine startup.

use std::collections::{HashMap, HashSet};
use std::io::{self, Read};
use std::path::Path;

use serde_json::Value as JsonValue;

use crate::reference_table::{
    fingerprints::reference_layout_fingerprint, fingerprints::script_packet_layout_fingerprint,
};

use super::dynamic_field::conversion::dynamic_value_to_binary;
use super::dynamic_field::validation::validate_dynamic_field_payload;
use super::dynamic_field::{dictionary_row, null_value};
use super::types::{
    AggregateLeaf, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32, DYNAMIC_TAG_F64,
    DYNAMIC_TAG_I8, DYNAMIC_TAG_I16, DYNAMIC_TAG_I32, DYNAMIC_TAG_I64, DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_STRING,
    DYNAMIC_TAG_U8, DYNAMIC_TAG_U16, DYNAMIC_TAG_U32, DYNAMIC_TAG_U64, DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3,
    DYNAMIC_TAG_VECTOR4, DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind, DynamicReferenceRole,
    FIELD_MAP_VERSION, FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF, FIELD_TAG_REFERENCE_RID, FieldBlobEntry, FieldEntry,
    FieldMapMetadata, MAX_REFERENCE_RID, ReferenceBinding, ReferenceContract, ReferenceContractId, ReferenceFieldRole,
    ReferenceImplementer, ReferenceTypeEntry, ReplicationPolicy, SerializedTypeOwnerKind,
};

pub(crate) const MAGIC: &[u8; 4] = b"ACSF";
const MAX_FIELD_BLOB_SIZE: u32 = u16::MAX as u32 + 17;
const RESERVED_SCRIPT_METADATA_PATH: &str = "__acacia";
const NO_REFERENCE_CONTRACT: u16 = u16::MAX;
type AggregateLayout = (Vec<AggregateLeaf>, Vec<(String, ReferenceContractId)>);

/// Load `field_map.bin` from the given path.
/// Returns empty metadata if the file does not exist.
#[path = "container/defaults.rs"]
mod defaults;
#[path = "container/io.rs"]
mod layout_io;
#[path = "container/parse.rs"]
mod parse;
#[path = "container/validate.rs"]
mod validate;

use defaults::*;
use layout_io::*;
pub use parse::{load_field_map, parse_field_map};
use validate::*;
