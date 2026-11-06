//! In-place element access over the dynamic array/list wire payload.
//!
//! The stored payload for a single-dimension array (or list) field is
//! `[i32 count][elem0][elem1]…`, where each element is encoded exactly as
//! `dynamic_field::write_dynamic_scalar` writes it for the field's `element_tag`
//! (a fixed-width little-endian run for primitive, enum and 16-byte reference
//! tags; a length-prefixed UTF-8 run for the string tag). A leading `-1` count
//! marks a null collection.
//!
//! These helpers let the woven `arr[i]` / `arr[i] = v` / `arr.Length` hot path go
//! straight to native storage: read one element's bytes, overwrite one element,
//! or read the length, all without materialising the whole array on the managed
//! heap. Fixed-width element access is O(1); string elements are walked from the
//! front because they are self-delimiting. The same codec backs the woven `List`
//! element accessors in a later stage.

use std::ops::Range;

use super::types::{
    DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32, DYNAMIC_TAG_F64,
    DYNAMIC_TAG_I8, DYNAMIC_TAG_I16, DYNAMIC_TAG_I32, DYNAMIC_TAG_I64, DYNAMIC_TAG_QUATERNION,
    DYNAMIC_TAG_STRING, DYNAMIC_TAG_U8, DYNAMIC_TAG_U16, DYNAMIC_TAG_U32, DYNAMIC_TAG_U64,
    DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3, DYNAMIC_TAG_VECTOR4, FIELD_TAG_ASSET_REF,
    FIELD_TAG_NODE_REF, FIELD_TAG_REFERENCE_RID, MAX_REFERENCE_RID,
};

/// Fixed serialized width of one element with `tag`, or `None` when the element
/// is not fixed-width (the string tag) or the tag is unknown. Callers that must
/// distinguish those two `None` cases special-case [`DYNAMIC_TAG_STRING`].
pub fn element_fixed_size(tag: u8) -> Option<usize> {
    match tag {
        DYNAMIC_TAG_BOOL | DYNAMIC_TAG_U8 | DYNAMIC_TAG_I8 => Some(1),
        DYNAMIC_TAG_I16 | DYNAMIC_TAG_U16 | DYNAMIC_TAG_CHAR => Some(2),
        DYNAMIC_TAG_F32 | DYNAMIC_TAG_I32 | DYNAMIC_TAG_U32 => Some(4),
        DYNAMIC_TAG_F64 | DYNAMIC_TAG_I64 | DYNAMIC_TAG_U64 | FIELD_TAG_REFERENCE_RID => Some(8),
        DYNAMIC_TAG_VECTOR2 => Some(8),
        DYNAMIC_TAG_VECTOR3 => Some(12),
        DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION => Some(16),
        FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => Some(16),
        _ => None,
    }
}

/// Serialized byte length of the element that starts at `pos` in `data`, given
/// its `element_tag`. Fixed-width tags ignore the contents; the string tag reads
/// its own little-endian `i32` length prefix (a `-1` prefix is a null element,
/// four bytes with no payload). `None` when the tag is unknown or the prefix runs
/// past the end of `data`.
fn element_len_at(data: &[u8], element_tag: u8, pos: usize) -> Option<usize> {
    if let Some(size) = element_fixed_size(element_tag) {
        return Some(size);
    }
    if matches!(element_tag, DYNAMIC_TAG_STRING | DYNAMIC_TAG_AGGREGATE) {
        let prefix = data.get(pos..pos.checked_add(4)?)?;
        let len = i32::from_le_bytes(prefix.try_into().ok()?);
        if len < 0 {
            if element_tag == DYNAMIC_TAG_AGGREGATE {
                return None;
            }
            return Some(4);
        }
        return 4usize.checked_add(len as usize);
    }
    None
}

/// The element count stored in `payload`, or `-1` for a null collection. `None`
/// when the payload is too short to hold the leading count.
pub fn array_len(payload: &[u8]) -> Option<i32> {
    let head = payload.get(0..4)?;
    Some(i32::from_le_bytes(head.try_into().ok()?))
}

/// Byte range `[start, end)` of element `index`, or `None` when the array is null
/// (count `< 0`), `index` is out of range, or the payload is malformed.
fn element_range(payload: &[u8], element_tag: u8, index: i32) -> Option<Range<usize>> {
    let count = array_len(payload)?;
    if count < 0 || index < 0 || index >= count {
        return None;
    }

    let mut pos = 4usize;
    for _ in 0..index {
        let len = element_len_at(payload, element_tag, pos)?;
        pos = pos.checked_add(len)?;
        if pos > payload.len() {
            return None;
        }
    }

    let len = element_len_at(payload, element_tag, pos)?;
    let end = pos.checked_add(len)?;
    if end > payload.len() {
        return None;
    }
    Some(pos..end)
}

/// Byte offset where element `index` begins, for `index` in `0..=count` (unlike
/// [`element_range`], an offset of exactly `count` is valid and points at the end
/// of the payload — the append boundary). `None` when the array is null, `index`
/// is out of the inclusive range, or the payload is malformed before `index`.
fn element_offset(payload: &[u8], element_tag: u8, index: i32) -> Option<usize> {
    let count = array_len(payload)?;
    if count < 0 || index < 0 || index > count {
        return None;
    }

    let mut pos = 4usize;
    for _ in 0..index {
        let len = element_len_at(payload, element_tag, pos)?;
        pos = pos.checked_add(len)?;
        if pos > payload.len() {
            return None;
        }
    }
    Some(pos)
}

/// True when `element` is a well-formed standalone encoding for `element_tag`: a
/// fixed-width tag's exact width, or a string tag's self-delimiting
/// length-prefixed run with no trailing bytes. Unknown tags are never well-formed.
fn element_is_well_formed(element_tag: u8, element: &[u8]) -> bool {
    if element_tag == FIELD_TAG_REFERENCE_RID {
        return element
            .try_into()
            .ok()
            .map(u64::from_le_bytes)
            .is_some_and(|rid| rid <= MAX_REFERENCE_RID);
    }
    if let Some(size) = element_fixed_size(element_tag) {
        element.len() == size
    } else if matches!(element_tag, DYNAMIC_TAG_STRING | DYNAMIC_TAG_AGGREGATE) {
        element_len_at(element, element_tag, 0) == Some(element.len())
    } else {
        false
    }
}

/// Copy the raw serialized bytes of element `index` out of `payload`. `None` for
/// a null array, an out-of-range index, or a malformed payload — the FFI maps
/// those to a null-reference / index-out-of-range signal for the managed caller.
pub fn array_get_element(payload: &[u8], element_tag: u8, index: i32) -> Option<Vec<u8>> {
    Some(array_get_element_slice(payload, element_tag, index)?.to_vec())
}

/// Borrow the raw serialized bytes of element `index` without allocating.
/// The returned slice is tied to `payload` and is intended for FFI count/copy
/// paths that consume it before mutating collection storage.
pub fn array_get_element_slice(payload: &[u8], element_tag: u8, index: i32) -> Option<&[u8]> {
    let range = element_range(payload, element_tag, index)?;
    Some(&payload[range])
}

/// Build a new payload with element `index` replaced by `new_element` (already
/// encoded for `element_tag`). The element count is unchanged. Fixed-width
/// replacements must be exactly the tag's width and string replacements must be a
/// well-formed length-prefixed run, so a malformed managed encode cannot corrupt
/// the elements that follow. `None` on a null array, out-of-range index, or an
/// ill-formed replacement.
pub fn array_set_element(
    payload: &[u8],
    element_tag: u8,
    index: i32,
    new_element: &[u8],
) -> Option<Vec<u8>> {
    let range = element_range(payload, element_tag, index)?;

    if !element_is_well_formed(element_tag, new_element) {
        return None;
    }

    let mut out = Vec::with_capacity(payload.len() - range.len() + new_element.len());
    out.extend_from_slice(&payload[..range.start]);
    out.extend_from_slice(new_element);
    out.extend_from_slice(&payload[range.end..]);
    Some(out)
}

/// Build a new payload with `new_element` (already encoded for `element_tag`)
/// inserted before element `index`, growing the count by one. `index` may be any
/// value in `0..=count`; `index == count` appends. This is the native grow
/// primitive behind the woven `List<T>.Add` / `List<T>.Insert` cutover — the same
/// element codec as [`array_set_element`], only the count changes. `None` on a
/// null collection, an out-of-range index (outside `0..=count`), or an ill-formed
/// replacement, so a bad managed encode can never desynchronise the count from the
/// bytes.
pub fn array_insert_element(
    payload: &[u8],
    element_tag: u8,
    index: i32,
    new_element: &[u8],
) -> Option<Vec<u8>> {
    let count = array_len(payload)?;
    if count < 0 {
        // A null collection has no positions to insert into; the caller must
        // materialise it with a whole-field assignment first.
        return None;
    }
    if !element_is_well_formed(element_tag, new_element) {
        return None;
    }

    let offset = element_offset(payload, element_tag, index)?;
    let new_count = count.checked_add(1)?;

    let mut out = Vec::with_capacity(payload.len() + new_element.len());
    out.extend_from_slice(&new_count.to_le_bytes());
    out.extend_from_slice(&payload[4..offset]);
    out.extend_from_slice(new_element);
    out.extend_from_slice(&payload[offset..]);
    Some(out)
}

/// Build a new payload with element `index` removed, shrinking the count by one.
/// This is the native shrink primitive behind the woven `List<T>.RemoveAt` /
/// `List<T>.Remove` cutover. `None` on a null collection, an out-of-range index
/// (outside `0..count`), or a payload malformed before `index`.
pub fn array_remove_element(payload: &[u8], element_tag: u8, index: i32) -> Option<Vec<u8>> {
    let count = array_len(payload)?;
    if count < 0 {
        return None;
    }
    let range = element_range(payload, element_tag, index)?;
    let new_count = count.checked_sub(1)?;

    let mut out = Vec::with_capacity(payload.len() - range.len());
    out.extend_from_slice(&new_count.to_le_bytes());
    out.extend_from_slice(&payload[4..range.start]);
    out.extend_from_slice(&payload[range.end..]);
    Some(out)
}

#[cfg(test)]
#[path = "../tests/field_map/array_element/mod.rs"]
mod tests;
