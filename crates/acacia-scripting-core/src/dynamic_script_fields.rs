use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::field_map::{
    build_hash_collection_index, validate_standalone, DictionaryUpsertOutcome, HashCollectionError,
    HashCollectionIndex, HashCollectionSpec,
};

/// Process-monotonic source of per-field change stamps. Every
/// [`DynamicScriptFields::set`] draws the next value, so a stamp uniquely
/// identifies one write across the whole process image. A managed string-field
/// cache reads a field's current stamp through the version probe and skips
/// re-materialising the bytes into a `string` while the stamp is unchanged.
///
/// Stamps start at 1 so `0` is a reserved "absent" sentinel: the version probe
/// reports `0` for a field with no stored value, which the managed getter maps
/// to `null` without an extra copy-out call.
static NEXT_DYNAMIC_VERSION: AtomicU64 = AtomicU64::new(1);

pub type DynamicDictionaryEntry = (Vec<u8>, Vec<u8>);

fn next_dynamic_version() -> u64 {
    NEXT_DYNAMIC_VERSION.fetch_add(1, Ordering::Relaxed)
}

/// Encoding used for an ECS-backed dynamic serialized field value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DynamicFieldEncoding {
    /// Authoritative generated binary storage shared with managed field accessors.
    Binary = 0,
}

impl DynamicFieldEncoding {
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Binary),
            _ => None,
        }
    }
}

/// One dynamic serialized field value.
///
/// `version` is a monotonic change stamp assigned by
/// [`DynamicScriptFields::set`]; it is metadata carried alongside the value, not
/// part of value identity. Two values with equal `encoding` and `bytes` are
/// equal regardless of their stamps, so equality assertions and the wire format
/// are unaffected by the caching machinery.
#[derive(Debug, Clone)]
pub struct DynamicFieldValue {
    pub encoding: DynamicFieldEncoding,
    pub bytes: Vec<u8>,
    pub version: u64,
}

impl PartialEq for DynamicFieldValue {
    fn eq(&self, other: &Self) -> bool {
        self.encoding == other.encoding && self.bytes == other.bytes
    }
}

impl Eq for DynamicFieldValue {}

impl DynamicFieldValue {
    /// Construct a value with the stamp left at `0`. The stamp is overwritten
    /// with a fresh monotonic value the moment the value is stored through
    /// [`DynamicScriptFields::set`], so callers never mint stamps themselves.
    pub fn binary(bytes: Vec<u8>) -> Self {
        Self {
            encoding: DynamicFieldEncoding::Binary,
            bytes,
            version: 0,
        }
    }
}

/// Variable-size serialized fields for an entity's attached scripts.
///
/// `ManagedScriptStore` owns one value per scripted entity. Fixed-size fields
/// stay in each managed script entry's fixed buffer; this holds strings, lists,
/// arrays, dictionaries, sets, and other variable-size values.
#[derive(Debug, Clone, Default)]
pub struct DynamicScriptFields {
    scripts: HashMap<u64, HashMap<String, DynamicFieldValue>>,
    collection_indexes: HashMap<u64, HashMap<String, HashCollectionIndex>>,
}

include!("dynamic_script_fields/core.rs");
include!("dynamic_script_fields/dictionary.rs");
include!("dynamic_script_fields/hash_set.rs");
include!("dynamic_script_fields/collection_storage.rs");
include!("dynamic_script_fields/encoding.rs");

#[cfg(test)]
mod tests {
    include!("dynamic_script_fields/tests/support.rs");
    include!("dynamic_script_fields/tests/basic.rs");
    include!("dynamic_script_fields/tests/dictionary.rs");
    include!("dynamic_script_fields/tests/equality.rs");
    include!("dynamic_script_fields/tests/storage.rs");
}
