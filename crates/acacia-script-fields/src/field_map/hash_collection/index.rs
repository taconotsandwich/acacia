use std::collections::HashMap;

use super::super::types::{
    DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32, DYNAMIC_TAG_F64, DYNAMIC_TAG_I8,
    DYNAMIC_TAG_I16, DYNAMIC_TAG_I32, DYNAMIC_TAG_I64, DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_STRING, DYNAMIC_TAG_U8,
    DYNAMIC_TAG_U16, DYNAMIC_TAG_U32, DYNAMIC_TAG_U64, DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3, DYNAMIC_TAG_VECTOR4,
    FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF, FIELD_TAG_REFERENCE_RID,
};
use super::scalars::{scalar_equal, scalar_hash, scalar_range};
use super::{HashCollectionEntry, HashCollectionError, HashCollectionIndex, HashCollectionSpec};

pub(crate) fn build_hash_collection_index(
    payload: &[u8],
    spec: HashCollectionSpec,
) -> Result<HashCollectionIndex, HashCollectionError> {
    validate_spec(spec)?;
    let count_bytes = payload.get(..4).ok_or(HashCollectionError::MalformedPayload)?;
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
    let Ok(count) = usize::try_from(count) else {
        return Err(HashCollectionError::MalformedPayload);
    };

    let minimum_entry_width = match spec {
        HashCollectionSpec::Dictionary { key_tag, value_tag } => {
            minimum_scalar_width(key_tag) + minimum_scalar_width(value_tag)
        }
        HashCollectionSpec::Set { element_tag } => minimum_scalar_width(element_tag),
    };
    let maximum_possible_count = payload.len().saturating_sub(4) / minimum_entry_width;
    if count > maximum_possible_count {
        return Err(HashCollectionError::MalformedPayload);
    }

    let mut index = HashCollectionIndex {
        spec,
        entries: Vec::with_capacity(count),
        buckets: HashMap::with_capacity(count),
    };
    let mut position = 4usize;

    for _ in 0..count {
        let (key_tag, value_tag, reject_null_key) = match spec {
            HashCollectionSpec::Dictionary { key_tag, value_tag } => (key_tag, Some(value_tag), true),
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

        let key_bytes = payload.get(key.clone()).ok_or(HashCollectionError::MalformedPayload)?;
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

pub(crate) fn validate_standalone(tag: u8, bytes: &[u8], reject_null_string: bool) -> Result<(), HashCollectionError> {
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

pub(super) fn scalar_fixed_size(tag: u8) -> Result<Option<usize>, HashCollectionError> {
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
