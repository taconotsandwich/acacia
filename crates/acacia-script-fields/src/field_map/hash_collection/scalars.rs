use std::ops::Range;

use super::super::types::{
    DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32, DYNAMIC_TAG_F64, DYNAMIC_TAG_I8,
    DYNAMIC_TAG_I16, DYNAMIC_TAG_I32, DYNAMIC_TAG_I64, DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_STRING, DYNAMIC_TAG_U8,
    DYNAMIC_TAG_U16, DYNAMIC_TAG_U32, DYNAMIC_TAG_U64, DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3, DYNAMIC_TAG_VECTOR4,
    FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF, FIELD_TAG_REFERENCE_RID, MAX_REFERENCE_RID,
};
use super::index::scalar_fixed_size;
use super::vectors_and_tests::{
    canonical_f32, canonical_f64, hash_byte, hash_bytes, hash_vector, string_payload, vector_equal,
};
use super::{FNV_OFFSET, HashCollectionError};

pub(super) fn scalar_range(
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
        std::str::from_utf8(&payload[prefix_end..end]).map_err(|_| HashCollectionError::MalformedPayload)?;
    }
    Ok(position..end)
}

pub(super) fn scalar_equal(tag: u8, left: &[u8], right: &[u8]) -> Result<bool, HashCollectionError> {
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

pub(super) fn scalar_hash(tag: u8, bytes: &[u8]) -> Result<u64, HashCollectionError> {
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
