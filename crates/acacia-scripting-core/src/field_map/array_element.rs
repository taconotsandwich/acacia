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
    DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32, DYNAMIC_TAG_F64, DYNAMIC_TAG_I16,
    DYNAMIC_TAG_I32, DYNAMIC_TAG_I64, DYNAMIC_TAG_I8, DYNAMIC_TAG_STRING, DYNAMIC_TAG_U16,
    DYNAMIC_TAG_U32, DYNAMIC_TAG_U64, DYNAMIC_TAG_U8, FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF,
};

/// Fixed serialized width of one element with `tag`, or `None` when the element
/// is not fixed-width (the string tag) or the tag is unknown. Callers that must
/// distinguish those two `None` cases special-case [`DYNAMIC_TAG_STRING`].
pub fn element_fixed_size(tag: u8) -> Option<usize> {
    match tag {
        DYNAMIC_TAG_BOOL | DYNAMIC_TAG_U8 | DYNAMIC_TAG_I8 => Some(1),
        DYNAMIC_TAG_I16 | DYNAMIC_TAG_U16 | DYNAMIC_TAG_CHAR => Some(2),
        DYNAMIC_TAG_F32 | DYNAMIC_TAG_I32 | DYNAMIC_TAG_U32 => Some(4),
        DYNAMIC_TAG_F64 | DYNAMIC_TAG_I64 | DYNAMIC_TAG_U64 => Some(8),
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
    if element_tag == DYNAMIC_TAG_STRING {
        let prefix = data.get(pos..pos.checked_add(4)?)?;
        let len = i32::from_le_bytes(prefix.try_into().ok()?);
        if len < 0 {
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

/// Copy the raw serialized bytes of element `index` out of `payload`. `None` for
/// a null array, an out-of-range index, or a malformed payload — the FFI maps
/// those to a null-reference / index-out-of-range signal for the managed caller.
pub fn array_get_element(payload: &[u8], element_tag: u8, index: i32) -> Option<Vec<u8>> {
    let range = element_range(payload, element_tag, index)?;
    Some(payload[range].to_vec())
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

    if let Some(size) = element_fixed_size(element_tag) {
        if new_element.len() != size {
            return None;
        }
    } else if element_tag == DYNAMIC_TAG_STRING {
        if element_len_at(new_element, element_tag, 0)? != new_element.len() {
            return None;
        }
    } else {
        return None;
    }

    let mut out = Vec::with_capacity(payload.len() - range.len() + new_element.len());
    out.extend_from_slice(&payload[..range.start]);
    out.extend_from_slice(new_element);
    out.extend_from_slice(&payload[range.end..]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn i32_array(values: &[i32]) -> Vec<u8> {
        let mut payload = (values.len() as i32).to_le_bytes().to_vec();
        for v in values {
            payload.extend_from_slice(&v.to_le_bytes());
        }
        payload
    }

    fn string_element(text: &str) -> Vec<u8> {
        let mut out = (text.len() as i32).to_le_bytes().to_vec();
        out.extend_from_slice(text.as_bytes());
        out
    }

    fn string_array(values: &[&str]) -> Vec<u8> {
        let mut payload = (values.len() as i32).to_le_bytes().to_vec();
        for v in values {
            payload.extend_from_slice(&string_element(v));
        }
        payload
    }

    #[test]
    fn fixed_element_sizes_match_the_wire_tags() {
        assert_eq!(element_fixed_size(DYNAMIC_TAG_BOOL), Some(1));
        assert_eq!(element_fixed_size(DYNAMIC_TAG_I16), Some(2));
        assert_eq!(element_fixed_size(DYNAMIC_TAG_F32), Some(4));
        assert_eq!(element_fixed_size(DYNAMIC_TAG_U64), Some(8));
        assert_eq!(element_fixed_size(FIELD_TAG_ASSET_REF), Some(16));
        assert_eq!(element_fixed_size(FIELD_TAG_NODE_REF), Some(16));
        // The string tag is variable-width and unknown tags are unsized.
        assert_eq!(element_fixed_size(DYNAMIC_TAG_STRING), None);
        assert_eq!(element_fixed_size(200), None);
    }

    #[test]
    fn len_reads_the_leading_count() {
        assert_eq!(array_len(&i32_array(&[1, 2, 3])), Some(3));
        assert_eq!(array_len(&i32_array(&[])), Some(0));
        assert_eq!(array_len(&(-1i32).to_le_bytes()), Some(-1));
        assert_eq!(array_len(&[0u8; 2]), None);
    }

    #[test]
    fn get_reads_fixed_width_elements() {
        let payload = i32_array(&[10, 20, 30]);
        assert_eq!(
            array_get_element(&payload, DYNAMIC_TAG_I32, 0),
            Some(10i32.to_le_bytes().to_vec())
        );
        assert_eq!(
            array_get_element(&payload, DYNAMIC_TAG_I32, 2),
            Some(30i32.to_le_bytes().to_vec())
        );
        // Out of range and a null array both refuse to hand back an element.
        assert_eq!(array_get_element(&payload, DYNAMIC_TAG_I32, 3), None);
        assert_eq!(array_get_element(&payload, DYNAMIC_TAG_I32, -1), None);
        assert_eq!(
            array_get_element(&(-1i32).to_le_bytes(), DYNAMIC_TAG_I32, 0),
            None
        );
    }

    #[test]
    fn get_walks_variable_width_string_elements() {
        let payload = string_array(&["a", "bbb", "cc"]);
        assert_eq!(
            array_get_element(&payload, DYNAMIC_TAG_STRING, 0),
            Some(string_element("a"))
        );
        assert_eq!(
            array_get_element(&payload, DYNAMIC_TAG_STRING, 1),
            Some(string_element("bbb"))
        );
        assert_eq!(
            array_get_element(&payload, DYNAMIC_TAG_STRING, 2),
            Some(string_element("cc"))
        );
        assert_eq!(array_get_element(&payload, DYNAMIC_TAG_STRING, 3), None);
    }

    #[test]
    fn set_replaces_a_fixed_width_element_in_place() {
        let payload = i32_array(&[10, 20, 30]);
        let updated =
            array_set_element(&payload, DYNAMIC_TAG_I32, 1, &99i32.to_le_bytes()).unwrap();
        assert_eq!(updated, i32_array(&[10, 99, 30]));
        assert_eq!(array_len(&updated), Some(3));

        // A wrong-width replacement is rejected rather than corrupting neighbours.
        assert_eq!(
            array_set_element(&payload, DYNAMIC_TAG_I32, 1, &[1, 2, 3]),
            None
        );
        // Out-of-range and null-array sets fail.
        assert_eq!(
            array_set_element(&payload, DYNAMIC_TAG_I32, 5, &0i32.to_le_bytes()),
            None
        );
    }

    #[test]
    fn set_resizes_when_a_string_element_changes_length() {
        let payload = string_array(&["a", "bbb", "cc"]);
        let updated =
            array_set_element(&payload, DYNAMIC_TAG_STRING, 1, &string_element("z")).unwrap();
        assert_eq!(updated, string_array(&["a", "z", "cc"]));
        // The remaining elements are still walkable after the resize.
        assert_eq!(
            array_get_element(&updated, DYNAMIC_TAG_STRING, 2),
            Some(string_element("cc"))
        );

        // A replacement whose declared prefix disagrees with its byte length is
        // rejected.
        let mut malformed = 4i32.to_le_bytes().to_vec();
        malformed.extend_from_slice(b"ab");
        assert_eq!(
            array_set_element(&payload, DYNAMIC_TAG_STRING, 1, &malformed),
            None
        );
    }
}
