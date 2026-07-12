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
    DYNAMIC_TAG_I16, DYNAMIC_TAG_I32, DYNAMIC_TAG_I64, DYNAMIC_TAG_I8, DYNAMIC_TAG_QUATERNION,
    DYNAMIC_TAG_STRING, DYNAMIC_TAG_U16, DYNAMIC_TAG_U32, DYNAMIC_TAG_U64, DYNAMIC_TAG_U8,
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

pub(crate) fn build_hash_collection_index(
    payload: &[u8],
    spec: HashCollectionSpec,
) -> Result<HashCollectionIndex, HashCollectionError> {
    validate_spec(spec)?;
    let count_bytes = payload
        .get(..4)
        .ok_or(HashCollectionError::MalformedPayload)?;
    let count = i32::from_le_bytes(
        count_bytes
            .try_into()
            .map_err(|_| HashCollectionError::MalformedPayload)?,
    );
    if count == -1 {
        return if payload.len() == 4 {
            Err(HashCollectionError::NullCollection)
        } else {
            Err(HashCollectionError::MalformedPayload)
        };
    }
    if count < -1 {
        return Err(HashCollectionError::MalformedPayload);
    }

    let minimum_entry_width = match spec {
        HashCollectionSpec::Dictionary { key_tag, value_tag } => {
            minimum_scalar_width(key_tag) + minimum_scalar_width(value_tag)
        }
        HashCollectionSpec::Set { element_tag } => minimum_scalar_width(element_tag),
    };
    let maximum_possible_count = payload.len().saturating_sub(4) / minimum_entry_width;
    if count as usize > maximum_possible_count {
        return Err(HashCollectionError::MalformedPayload);
    }

    let mut index = HashCollectionIndex {
        spec,
        entries: Vec::with_capacity(count as usize),
        buckets: HashMap::with_capacity(count as usize),
    };
    let mut position = 4usize;

    for _ in 0..count {
        let (key_tag, value_tag, reject_null_key) = match spec {
            HashCollectionSpec::Dictionary { key_tag, value_tag } => {
                (key_tag, Some(value_tag), true)
            }
            HashCollectionSpec::Set { element_tag } => (element_tag, None, false),
        };
        let key = scalar_range(payload, key_tag, position, reject_null_key)?;
        position = key.end;
        let value = if let Some(value_tag) = value_tag {
            let value = scalar_range(payload, value_tag, position, false)?;
            position = value.end;
            Some(value)
        } else {
            None
        };

        let key_bytes = payload
            .get(key.clone())
            .ok_or(HashCollectionError::MalformedPayload)?;
        let hash = scalar_hash(key_tag, key_bytes)?;
        let duplicate = index.buckets.get(&hash).and_then(|candidates| {
            candidates.iter().copied().find(|candidate| {
                let stored = &payload[index.entries[*candidate].key.clone()];
                scalar_equal(key_tag, stored, key_bytes).unwrap_or(false)
            })
        });

        if let Some(duplicate) = duplicate {
            if value.is_some() {
                index.entries[duplicate].value = value;
            }
        } else {
            let entry_index = index.entries.len();
            index.entries.push(HashCollectionEntry { key, value });
            index.buckets.entry(hash).or_default().push(entry_index);
        }
    }

    if position != payload.len() {
        return Err(HashCollectionError::MalformedPayload);
    }
    Ok(index)
}

pub(crate) fn validate_standalone(
    tag: u8,
    bytes: &[u8],
    reject_null_string: bool,
) -> Result<(), HashCollectionError> {
    let range = scalar_range(bytes, tag, 0, reject_null_string).map_err(|error| match error {
        HashCollectionError::InvalidTag(tag) => HashCollectionError::InvalidTag(tag),
        _ => HashCollectionError::InvalidElement,
    })?;
    if range.end != bytes.len() {
        return Err(HashCollectionError::InvalidElement);
    }
    Ok(())
}

fn validate_spec(spec: HashCollectionSpec) -> Result<(), HashCollectionError> {
    match spec {
        HashCollectionSpec::Dictionary { key_tag, value_tag } => {
            scalar_fixed_size(key_tag)?;
            scalar_fixed_size(value_tag)?;
        }
        HashCollectionSpec::Set { element_tag } => {
            scalar_fixed_size(element_tag)?;
        }
    }
    Ok(())
}

fn scalar_fixed_size(tag: u8) -> Result<Option<usize>, HashCollectionError> {
    let size = match tag {
        DYNAMIC_TAG_BOOL | DYNAMIC_TAG_U8 | DYNAMIC_TAG_I8 => Some(1),
        DYNAMIC_TAG_I16 | DYNAMIC_TAG_U16 | DYNAMIC_TAG_CHAR => Some(2),
        DYNAMIC_TAG_F32 | DYNAMIC_TAG_I32 | DYNAMIC_TAG_U32 => Some(4),
        DYNAMIC_TAG_F64 | DYNAMIC_TAG_I64 | DYNAMIC_TAG_U64 | FIELD_TAG_REFERENCE_RID => Some(8),
        DYNAMIC_TAG_VECTOR2 => Some(8),
        DYNAMIC_TAG_VECTOR3 => Some(12),
        DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION => Some(16),
        FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => Some(16),
        DYNAMIC_TAG_STRING | DYNAMIC_TAG_AGGREGATE => None,
        _ => return Err(HashCollectionError::InvalidTag(tag)),
    };
    Ok(size)
}

fn minimum_scalar_width(tag: u8) -> usize {
    scalar_fixed_size(tag)
        .expect("collection spec was validated")
        .unwrap_or(4)
}

fn scalar_range(
    payload: &[u8],
    tag: u8,
    position: usize,
    reject_null_string: bool,
) -> Result<Range<usize>, HashCollectionError> {
    if let Some(width) = scalar_fixed_size(tag)? {
        let end = position
            .checked_add(width)
            .filter(|end| *end <= payload.len())
            .ok_or(HashCollectionError::MalformedPayload)?;
        if tag == FIELD_TAG_REFERENCE_RID
            && u64::from_le_bytes(
                payload[position..end]
                    .try_into()
                    .map_err(|_| HashCollectionError::MalformedPayload)?,
            ) > MAX_REFERENCE_RID
        {
            return Err(HashCollectionError::MalformedPayload);
        }
        return Ok(position..end);
    }

    let prefix_end = position
        .checked_add(4)
        .filter(|end| *end <= payload.len())
        .ok_or(HashCollectionError::MalformedPayload)?;
    let length = i32::from_le_bytes(
        payload[position..prefix_end]
            .try_into()
            .map_err(|_| HashCollectionError::MalformedPayload)?,
    );
    if length == -1 {
        if tag == DYNAMIC_TAG_AGGREGATE {
            return Err(HashCollectionError::MalformedPayload);
        }
        return if reject_null_string {
            Err(HashCollectionError::MalformedPayload)
        } else {
            Ok(position..prefix_end)
        };
    }
    if length < -1 {
        return Err(HashCollectionError::MalformedPayload);
    }
    let end = prefix_end
        .checked_add(length as usize)
        .filter(|end| *end <= payload.len())
        .ok_or(HashCollectionError::MalformedPayload)?;
    if tag == DYNAMIC_TAG_STRING {
        std::str::from_utf8(&payload[prefix_end..end])
            .map_err(|_| HashCollectionError::MalformedPayload)?;
    }
    Ok(position..end)
}

fn scalar_equal(tag: u8, left: &[u8], right: &[u8]) -> Result<bool, HashCollectionError> {
    match tag {
        DYNAMIC_TAG_F32 => Ok(canonical_f32(left)? == canonical_f32(right)?),
        DYNAMIC_TAG_F64 => Ok(canonical_f64(left)? == canonical_f64(right)?),
        DYNAMIC_TAG_VECTOR2 => vector_equal(left, right, 2),
        DYNAMIC_TAG_VECTOR3 => vector_equal(left, right, 3),
        DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION => vector_equal(left, right, 4),
        DYNAMIC_TAG_BOOL => Ok((left[0] != 0) == (right[0] != 0)),
        DYNAMIC_TAG_STRING => {
            let left_null = string_payload(left)?.is_none();
            let right_null = string_payload(right)?.is_none();
            if left_null || right_null {
                Ok(left_null == right_null)
            } else {
                Ok(string_payload(left)? == string_payload(right)?)
            }
        }
        DYNAMIC_TAG_AGGREGATE => Ok(left == right),
        DYNAMIC_TAG_I32
        | DYNAMIC_TAG_I64
        | DYNAMIC_TAG_I16
        | DYNAMIC_TAG_U32
        | DYNAMIC_TAG_U64
        | DYNAMIC_TAG_U8
        | DYNAMIC_TAG_I8
        | DYNAMIC_TAG_U16
        | DYNAMIC_TAG_CHAR
        | FIELD_TAG_ASSET_REF
        | FIELD_TAG_NODE_REF
        | FIELD_TAG_REFERENCE_RID => Ok(left == right),
        _ => Err(HashCollectionError::InvalidTag(tag)),
    }
}

fn scalar_hash(tag: u8, bytes: &[u8]) -> Result<u64, HashCollectionError> {
    let mut hash = FNV_OFFSET;
    hash_byte(&mut hash, tag);
    match tag {
        DYNAMIC_TAG_F32 => hash_bytes(&mut hash, &canonical_f32(bytes)?.to_le_bytes()),
        DYNAMIC_TAG_F64 => hash_bytes(&mut hash, &canonical_f64(bytes)?.to_le_bytes()),
        DYNAMIC_TAG_VECTOR2 => hash_vector(&mut hash, bytes, 2)?,
        DYNAMIC_TAG_VECTOR3 => hash_vector(&mut hash, bytes, 3)?,
        DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION => hash_vector(&mut hash, bytes, 4)?,
        DYNAMIC_TAG_BOOL => hash_byte(&mut hash, u8::from(bytes[0] != 0)),
        DYNAMIC_TAG_STRING => match string_payload(bytes)? {
            None => hash_byte(&mut hash, 0),
            Some(value) => {
                hash_byte(&mut hash, 1);
                hash_bytes(&mut hash, value);
            }
        },
        DYNAMIC_TAG_AGGREGATE => hash_bytes(&mut hash, bytes),
        DYNAMIC_TAG_I32
        | DYNAMIC_TAG_I64
        | DYNAMIC_TAG_I16
        | DYNAMIC_TAG_U32
        | DYNAMIC_TAG_U64
        | DYNAMIC_TAG_U8
        | DYNAMIC_TAG_I8
        | DYNAMIC_TAG_U16
        | DYNAMIC_TAG_CHAR
        | FIELD_TAG_ASSET_REF
        | FIELD_TAG_NODE_REF
        | FIELD_TAG_REFERENCE_RID => hash_bytes(&mut hash, bytes),
        _ => return Err(HashCollectionError::InvalidTag(tag)),
    }
    Ok(hash)
}

fn vector_equal(
    left: &[u8],
    right: &[u8],
    component_count: usize,
) -> Result<bool, HashCollectionError> {
    let expected_width = component_count * std::mem::size_of::<f32>();
    if left.len() != expected_width || right.len() != expected_width {
        return Err(HashCollectionError::MalformedPayload);
    }
    for (left, right) in left.chunks_exact(4).zip(right.chunks_exact(4)) {
        if canonical_f32(left)? != canonical_f32(right)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn hash_vector(
    hash: &mut u64,
    bytes: &[u8],
    component_count: usize,
) -> Result<(), HashCollectionError> {
    let expected_width = component_count * std::mem::size_of::<f32>();
    if bytes.len() != expected_width {
        return Err(HashCollectionError::MalformedPayload);
    }
    for component in bytes.chunks_exact(4) {
        hash_bytes(hash, &canonical_f32(component)?.to_le_bytes());
    }
    Ok(())
}

fn canonical_f32(bytes: &[u8]) -> Result<u32, HashCollectionError> {
    let bits = u32::from_le_bytes(
        bytes
            .try_into()
            .map_err(|_| HashCollectionError::MalformedPayload)?,
    );
    let value = f32::from_bits(bits);
    Ok(if value == 0.0 {
        0
    } else if value.is_nan() {
        f32::NAN.to_bits()
    } else {
        bits
    })
}

fn canonical_f64(bytes: &[u8]) -> Result<u64, HashCollectionError> {
    let bits = u64::from_le_bytes(
        bytes
            .try_into()
            .map_err(|_| HashCollectionError::MalformedPayload)?,
    );
    let value = f64::from_bits(bits);
    Ok(if value == 0.0 {
        0
    } else if value.is_nan() {
        f64::NAN.to_bits()
    } else {
        bits
    })
}

fn string_payload(bytes: &[u8]) -> Result<Option<&[u8]>, HashCollectionError> {
    let prefix = bytes
        .get(..4)
        .ok_or(HashCollectionError::MalformedPayload)?;
    let length = i32::from_le_bytes(
        prefix
            .try_into()
            .map_err(|_| HashCollectionError::MalformedPayload)?,
    );
    if length == -1 {
        return if bytes.len() == 4 {
            Ok(None)
        } else {
            Err(HashCollectionError::MalformedPayload)
        };
    }
    if length < -1 {
        return Err(HashCollectionError::MalformedPayload);
    }
    let payload = bytes
        .get(4..)
        .filter(|payload| payload.len() == length as usize)
        .ok_or(HashCollectionError::MalformedPayload)?;
    std::str::from_utf8(payload).map_err(|_| HashCollectionError::MalformedPayload)?;
    Ok(Some(payload))
}

fn hash_byte(hash: &mut u64, value: u8) {
    *hash ^= u64::from(value);
    *hash = hash.wrapping_mul(FNV_PRIME);
}

fn hash_bytes(hash: &mut u64, bytes: &[u8]) {
    for &byte in bytes {
        hash_byte(hash, byte);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dictionary(entries: &[(&[u8], &[u8])]) -> Vec<u8> {
        let mut payload = (entries.len() as i32).to_le_bytes().to_vec();
        for (key, value) in entries {
            payload.extend_from_slice(key);
            payload.extend_from_slice(value);
        }
        payload
    }

    #[test]
    fn dictionary_duplicates_keep_first_position_and_last_value() {
        let one = 1i32.to_le_bytes();
        let two = 2i32.to_le_bytes();
        let ten = 10i32.to_le_bytes();
        let twenty = 20i32.to_le_bytes();
        let thirty = 30i32.to_le_bytes();
        let payload = dictionary(&[(&one, &ten), (&two, &twenty), (&one, &thirty)]);
        let index = build_hash_collection_index(
            &payload,
            HashCollectionSpec::Dictionary {
                key_tag: DYNAMIC_TAG_I32,
                value_tag: DYNAMIC_TAG_I32,
            },
        )
        .unwrap();

        assert_eq!(index.entries.len(), 2);
        assert_eq!(index.find(&payload, &one).unwrap(), Some(0));
        assert_eq!(index.find(&payload, &two).unwrap(), Some(1));
        assert_eq!(&payload[index.entries[0].value.clone().unwrap()], &thirty);
    }

    #[test]
    fn managed_float_equality_canonicalizes_zero_and_nan() {
        let plus_zero = 0.0f32.to_le_bytes();
        let minus_zero = (-0.0f32).to_le_bytes();
        assert!(scalar_equal(DYNAMIC_TAG_F32, &plus_zero, &minus_zero).unwrap());
        assert_eq!(
            scalar_hash(DYNAMIC_TAG_F32, &plus_zero).unwrap(),
            scalar_hash(DYNAMIC_TAG_F32, &minus_zero).unwrap()
        );

        let first_nan = f32::from_bits(0x7fc0_0001).to_le_bytes();
        let second_nan = f32::from_bits(0xffc0_1234).to_le_bytes();
        assert!(scalar_equal(DYNAMIC_TAG_F32, &first_nan, &second_nan).unwrap());
        assert_eq!(
            scalar_hash(DYNAMIC_TAG_F32, &first_nan).unwrap(),
            scalar_hash(DYNAMIC_TAG_F32, &second_nan).unwrap()
        );

        let plus_zero = 0.0f64.to_le_bytes();
        let minus_zero = (-0.0f64).to_le_bytes();
        assert!(scalar_equal(DYNAMIC_TAG_F64, &plus_zero, &minus_zero).unwrap());
        assert_eq!(
            scalar_hash(DYNAMIC_TAG_F64, &plus_zero).unwrap(),
            scalar_hash(DYNAMIC_TAG_F64, &minus_zero).unwrap()
        );

        let first_nan = f64::from_bits(0x7ff8_0000_0000_0001).to_le_bytes();
        let second_nan = f64::from_bits(0xfff8_0000_0000_1234).to_le_bytes();
        assert!(scalar_equal(DYNAMIC_TAG_F64, &first_nan, &second_nan).unwrap());
        assert_eq!(
            scalar_hash(DYNAMIC_TAG_F64, &first_nan).unwrap(),
            scalar_hash(DYNAMIC_TAG_F64, &second_nan).unwrap()
        );
    }

    #[test]
    fn managed_vector_equality_canonicalizes_each_float_component() {
        fn encoded(components: &[u32]) -> Vec<u8> {
            components
                .iter()
                .flat_map(|component| component.to_le_bytes())
                .collect()
        }

        for (tag, component_count) in [
            (DYNAMIC_TAG_VECTOR2, 2),
            (DYNAMIC_TAG_VECTOR3, 3),
            (DYNAMIC_TAG_VECTOR4, 4),
            (DYNAMIC_TAG_QUATERNION, 4),
        ] {
            let mut left = vec![0.0f32.to_bits(), 0x7fc0_0001];
            let mut right = vec![(-0.0f32).to_bits(), 0xffc0_1234];
            while left.len() < component_count {
                let component = left.len() as f32 + 0.25;
                left.push(component.to_bits());
                right.push(component.to_bits());
            }
            let left = encoded(&left);
            let right = encoded(&right);

            assert!(scalar_equal(tag, &left, &right).unwrap());
            assert_eq!(
                scalar_hash(tag, &left).unwrap(),
                scalar_hash(tag, &right).unwrap()
            );

            let mut different = right.clone();
            different[0..4].copy_from_slice(&1.0f32.to_le_bytes());
            assert!(!scalar_equal(tag, &left, &different).unwrap());
        }
    }

    #[test]
    fn quaternion_collection_equality_is_component_not_rotation_equivalence() {
        fn encoded(components: [f32; 4]) -> Vec<u8> {
            components.into_iter().flat_map(f32::to_le_bytes).collect()
        }

        let quaternion = encoded([0.1, 0.2, 0.3, 0.9]);
        let negated = encoded([-0.1, -0.2, -0.3, -0.9]);
        assert!(!scalar_equal(DYNAMIC_TAG_QUATERNION, &quaternion, &negated).unwrap());
    }

    #[test]
    fn vector_hashing_rejects_wrong_wire_widths() {
        assert_eq!(
            scalar_equal(DYNAMIC_TAG_VECTOR3, &[0; 16], &[0; 16]),
            Err(HashCollectionError::MalformedPayload)
        );
        assert_eq!(
            scalar_hash(DYNAMIC_TAG_VECTOR4, &[0; 12]),
            Err(HashCollectionError::MalformedPayload)
        );
    }

    #[test]
    fn aggregate_hashing_uses_exact_canonical_wire_bytes() {
        let aggregate = |body: &[u8]| {
            let mut bytes = (body.len() as i32).to_le_bytes().to_vec();
            bytes.extend_from_slice(body);
            bytes
        };
        let first = aggregate(&[1, 2, 3, 4]);
        let same = aggregate(&[1, 2, 3, 4]);
        let different = aggregate(&[1, 2, 3, 5]);
        assert!(scalar_equal(DYNAMIC_TAG_AGGREGATE, &first, &same).unwrap());
        assert_eq!(
            scalar_hash(DYNAMIC_TAG_AGGREGATE, &first).unwrap(),
            scalar_hash(DYNAMIC_TAG_AGGREGATE, &same).unwrap()
        );
        assert!(!scalar_equal(DYNAMIC_TAG_AGGREGATE, &first, &different).unwrap());
        assert_ne!(
            scalar_hash(DYNAMIC_TAG_AGGREGATE, &first).unwrap(),
            scalar_hash(DYNAMIC_TAG_AGGREGATE, &different).unwrap()
        );
        assert_eq!(
            validate_standalone(DYNAMIC_TAG_AGGREGATE, &(-1i32).to_le_bytes(), false),
            Err(HashCollectionError::InvalidElement)
        );
    }

    #[test]
    fn malformed_and_null_payloads_are_distinct() {
        let spec = HashCollectionSpec::Set {
            element_tag: DYNAMIC_TAG_I32,
        };
        assert_eq!(
            build_hash_collection_index(&(-1i32).to_le_bytes(), spec),
            Err(HashCollectionError::NullCollection)
        );
        assert_eq!(
            build_hash_collection_index(&(-2i32).to_le_bytes(), spec),
            Err(HashCollectionError::MalformedPayload)
        );
        assert_eq!(
            build_hash_collection_index(&[0, 0, 0, 0, 9], spec),
            Err(HashCollectionError::MalformedPayload)
        );
        assert_eq!(
            build_hash_collection_index(&i32::MAX.to_le_bytes(), spec),
            Err(HashCollectionError::MalformedPayload)
        );
    }
}
