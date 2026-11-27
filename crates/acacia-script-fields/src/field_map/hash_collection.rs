//! Indexed access over the flat dictionary and hash-set dynamic-field wires.
//!
//! Dictionaries remain encoded as `[i32 count][key][value]...`; hash sets use
//! `[i32 count][element]...`. The index built here is deliberately a sidecar:
//! it contains only byte ranges into the authoritative payload and can be
//! discarded after any whole-field write without changing the serialized
//! representation.

use std::collections::HashMap;
use std::fmt;
use std::ops::Range;

use super::types::{
    DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32, DYNAMIC_TAG_F64,
    DYNAMIC_TAG_I8, DYNAMIC_TAG_I16, DYNAMIC_TAG_I32, DYNAMIC_TAG_I64, DYNAMIC_TAG_QUATERNION,
    DYNAMIC_TAG_STRING, DYNAMIC_TAG_U8, DYNAMIC_TAG_U16, DYNAMIC_TAG_U32, DYNAMIC_TAG_U64,
    DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3, DYNAMIC_TAG_VECTOR4, FIELD_TAG_ASSET_REF,
    FIELD_TAG_NODE_REF, FIELD_TAG_REFERENCE_RID, MAX_REFERENCE_RID,
};

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// Failure while validating or operating on an indexed dynamic collection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HashCollectionError {
    /// The requested script field has no stored dynamic value.
    FieldNotFound,
    /// The stored field is not the generated binary encoding.
    WrongEncoding,
    /// The stored count is the `-1` null-collection sentinel.
    NullCollection,
    /// A key, value, or element tag is not supported by the scalar wire codec.
    InvalidTag(u8),
    /// A caller-provided standalone key, value, or element is ill-formed.
    InvalidElement,
    /// The stored collection payload is truncated, inconsistent, or has
    /// trailing bytes.
    MalformedPayload,
}

impl fmt::Display for HashCollectionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FieldNotFound => formatter.write_str("dynamic collection field was not found"),
            Self::WrongEncoding => formatter.write_str("dynamic collection is not binary encoded"),
            Self::NullCollection => formatter.write_str("dynamic collection is null"),
            Self::InvalidTag(tag) => write!(formatter, "unsupported dynamic scalar tag {tag}"),
            Self::InvalidElement => {
                formatter.write_str("invalid encoded dynamic collection element")
            }
            Self::MalformedPayload => formatter.write_str("malformed dynamic collection payload"),
        }
    }
}

impl std::error::Error for HashCollectionError {}

/// Result of a dictionary add/indexer write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DictionaryUpsertOutcome {
    /// A new key was appended.
    Inserted,
    /// The value associated with an existing key was replaced.
    Replaced,
    /// Add-only mode found an equal key and left the payload untouched.
    AlreadyExists,
}

/// Shape and scalar tags used to interpret one flat collection payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HashCollectionSpec {
    Dictionary { key_tag: u8, value_tag: u8 },
    Set { element_tag: u8 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HashCollectionEntry {
    pub(crate) key: Range<usize>,
    pub(crate) value: Option<Range<usize>>,
}

/// Lazily-built lookup data. Duplicate dictionary keys retain the first key's
/// position but point at the last value, matching `Dictionary` initializer
/// normalization. Duplicate set elements retain only their first position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HashCollectionIndex {
    pub(crate) spec: HashCollectionSpec,
    pub(crate) entries: Vec<HashCollectionEntry>,
    buckets: HashMap<u64, Vec<usize>>,
}

impl HashCollectionIndex {
    pub(crate) fn find(
        &self,
        payload: &[u8],
        encoded_key: &[u8],
    ) -> Result<Option<usize>, HashCollectionError> {
        let (tag, reject_null_string) = match self.spec {
            HashCollectionSpec::Dictionary { key_tag, .. } => (key_tag, true),
            HashCollectionSpec::Set { element_tag } => (element_tag, false),
        };
        validate_standalone(tag, encoded_key, reject_null_string)?;
        let hash = scalar_hash(tag, encoded_key)?;
        let Some(candidates) = self.buckets.get(&hash) else {
            return Ok(None);
        };
        for &index in candidates {
            let stored = payload
                .get(self.entries[index].key.clone())
                .ok_or(HashCollectionError::MalformedPayload)?;
            if scalar_equal(tag, stored, encoded_key)? {
                return Ok(Some(index));
            }
        }
        Ok(None)
    }
}

include!("hash_collection/index.rs");
include!("hash_collection/scalars.rs");
include!("hash_collection/vectors_and_tests.rs");
