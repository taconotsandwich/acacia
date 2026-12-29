use std::io::Cursor;

use super::super::cursor::{read_exact, read_i32, read_u8, read_u32, read_u64, write_i32};
use super::super::hash_collection::{HashCollectionSpec, index::build_hash_collection_index};
use super::super::types::{
    AggregateLeaf, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32, DYNAMIC_TAG_F64,
    DYNAMIC_TAG_I8, DYNAMIC_TAG_I16, DYNAMIC_TAG_I32, DYNAMIC_TAG_I64, DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_STRING,
    DYNAMIC_TAG_U8, DYNAMIC_TAG_U16, DYNAMIC_TAG_U32, DYNAMIC_TAG_U64, DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3,
    DYNAMIC_TAG_VECTOR4, DynamicFieldEntry, DynamicFieldKind, FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF,
    FIELD_TAG_REFERENCE_RID, MAX_REFERENCE_RID,
};

/// Validate one standalone dynamic role payload. Aggregate roles are checked
/// against their flattened leaf layout, including exact body consumption and
/// the canonical encodings required by native byte equality. Non-aggregate
/// roles retain their established scalar wire semantics.
pub fn validate_dynamic_role_payload(bytes: &[u8], tag: u8, layout: &[AggregateLeaf]) -> bool {
    let mut cursor = Cursor::new(bytes);
    validate_dynamic_role_wire(&mut cursor, tag, layout) && cursor_at_end(&cursor)
}

/// Validate a complete scalar/collection payload against its field-map entry.
/// This is the mutation/default/load boundary check used before bytes enter
/// `DynamicScriptFields`.
pub fn validate_dynamic_field_payload(bytes: &[u8], field: &DynamicFieldEntry) -> bool {
    let mut cursor = Cursor::new(bytes);
    let valid = match field.kind {
        DynamicFieldKind::Scalar => validate_dynamic_role_wire(&mut cursor, field.value_tag, &field.value_layout),
        DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => {
            validate_collection_wire(&mut cursor, field.element_tag, &field.element_layout)
        }
        DynamicFieldKind::Dictionary => {
            let Some(count) = read_i32(&mut cursor) else {
                return false;
            };
            if count == -1 {
                true
            } else if count < 0 {
                false
            } else {
                (0..count).all(|_| {
                    validate_dynamic_role_wire(&mut cursor, field.key_tag, &field.key_layout)
                        && validate_dynamic_role_wire(&mut cursor, field.value_tag, &field.value_layout)
                })
            }
        }
    };
    valid && cursor_at_end(&cursor)
}

fn validate_collection_wire(cursor: &mut Cursor<&[u8]>, tag: u8, layout: &[AggregateLeaf]) -> bool {
    let Some(count) = read_i32(cursor) else {
        return false;
    };
    if count == -1 {
        return true;
    }
    count >= 0 && (0..count).all(|_| validate_dynamic_role_wire(cursor, tag, layout))
}

fn validate_dynamic_role_wire(cursor: &mut Cursor<&[u8]>, tag: u8, layout: &[AggregateLeaf]) -> bool {
    if tag == DYNAMIC_TAG_AGGREGATE {
        return validate_dynamic_aggregate_wire(cursor, layout);
    }
    layout.is_empty() && validate_dynamic_scalar_wire(cursor, tag, false)
}

fn validate_dynamic_aggregate_wire(cursor: &mut Cursor<&[u8]>, layout: &[AggregateLeaf]) -> bool {
    if layout.is_empty() {
        return false;
    }
    let Some(body_len) = read_i32(cursor) else {
        return false;
    };
    if body_len < 0 {
        return false;
    }
    let start = cursor.position() as usize;
    let Some(end) = start.checked_add(body_len as usize) else {
        return false;
    };
    let Some(body) = cursor.get_ref().get(start..end) else {
        return false;
    };
    let mut body_cursor = Cursor::new(body);
    if !layout
        .iter()
        .all(|leaf| validate_dynamic_scalar_wire(&mut body_cursor, leaf.tag, true))
        || !cursor_at_end(&body_cursor)
    {
        return false;
    }
    cursor.set_position(end as u64);
    true
}

fn validate_dynamic_scalar_wire(cursor: &mut Cursor<&[u8]>, tag: u8, require_canonical: bool) -> bool {
    match tag {
        DYNAMIC_TAG_F32 => read_u32(cursor).is_some_and(|bits| !require_canonical || bits == canonical_f32_bits(bits)),
        DYNAMIC_TAG_I32 | DYNAMIC_TAG_U32 => read_exact::<4>(cursor).is_some(),
        DYNAMIC_TAG_BOOL => read_u8(cursor).is_some_and(|value| !require_canonical || value <= 1),
        DYNAMIC_TAG_F64 => read_u64(cursor).is_some_and(|bits| !require_canonical || bits == canonical_f64_bits(bits)),
        DYNAMIC_TAG_I64 | DYNAMIC_TAG_U64 => read_exact::<8>(cursor).is_some(),
        FIELD_TAG_REFERENCE_RID => read_u64(cursor).is_some_and(|rid| rid <= MAX_REFERENCE_RID),
        DYNAMIC_TAG_I16 | DYNAMIC_TAG_U16 | DYNAMIC_TAG_CHAR => read_exact::<2>(cursor).is_some(),
        DYNAMIC_TAG_VECTOR2 => validate_float_lanes(cursor, 2, require_canonical),
        DYNAMIC_TAG_VECTOR3 => validate_float_lanes(cursor, 3, require_canonical),
        DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION => validate_float_lanes(cursor, 4, require_canonical),
        DYNAMIC_TAG_U8 | DYNAMIC_TAG_I8 => read_u8(cursor).is_some(),
        DYNAMIC_TAG_STRING => validate_string_wire(cursor),
        FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => read_exact::<16>(cursor).is_some(),
        _ => false,
    }
}

fn validate_float_lanes(cursor: &mut Cursor<&[u8]>, count: usize, require_canonical: bool) -> bool {
    (0..count).all(|_| read_u32(cursor).is_some_and(|bits| !require_canonical || bits == canonical_f32_bits(bits)))
}

fn validate_string_wire(cursor: &mut Cursor<&[u8]>) -> bool {
    let Some(length) = read_i32(cursor) else {
        return false;
    };
    if length == -1 {
        return true;
    }
    if length < 0 {
        return false;
    }
    let position = cursor.position() as usize;
    let Some(end) = position.checked_add(length as usize) else {
        return false;
    };
    let Some(bytes) = cursor.get_ref().get(position..end) else {
        return false;
    };
    if std::str::from_utf8(bytes).is_err() {
        return false;
    }
    cursor.set_position(end as u64);
    true
}

fn canonical_f32_bits(bits: u32) -> u32 {
    let value = f32::from_bits(bits);
    if value == 0.0 {
        0
    } else if value.is_nan() {
        0x7fc0_0000
    } else {
        bits
    }
}

fn canonical_f64_bits(bits: u64) -> u64 {
    let value = f64::from_bits(bits);
    if value == 0.0 {
        0
    } else if value.is_nan() {
        0x7ff8_0000_0000_0000
    } else {
        bits
    }
}

pub(in super::super) fn normalize_collection_payload(bytes: Vec<u8>, spec: HashCollectionSpec) -> Option<Vec<u8>> {
    let index = build_hash_collection_index(&bytes, spec).ok()?;
    let mut normalized = Vec::with_capacity(bytes.len());
    write_i32(&mut normalized, i32::try_from(index.entries.len()).ok()?);
    for entry in index.entries {
        normalized.extend_from_slice(bytes.get(entry.key)?);
        if let Some(value) = entry.value {
            normalized.extend_from_slice(bytes.get(value)?);
        }
    }
    Some(normalized)
}

pub(super) fn null_collection_payload(bytes: &[u8]) -> Option<bool> {
    let count = i32::from_le_bytes(bytes.get(..4)?.try_into().ok()?);
    match count {
        -1 => Some(bytes.len() == 4),
        count if count < -1 => None,
        _ => Some(false),
    }
}

pub(super) fn cursor_at_end(cursor: &Cursor<&[u8]>) -> bool {
    cursor.position() as usize == cursor.get_ref().len()
}
