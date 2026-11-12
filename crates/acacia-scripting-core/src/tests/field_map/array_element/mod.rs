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
    assert_eq!(element_fixed_size(DYNAMIC_TAG_VECTOR2), Some(8));
    assert_eq!(element_fixed_size(DYNAMIC_TAG_VECTOR3), Some(12));
    assert_eq!(element_fixed_size(DYNAMIC_TAG_VECTOR4), Some(16));
    assert_eq!(element_fixed_size(DYNAMIC_TAG_QUATERNION), Some(16));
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
fn borrowed_get_points_into_the_original_payload() {
    let payload = i32_array(&[10, 20, 30]);
    let element = array_get_element_slice(&payload, DYNAMIC_TAG_I32, 1).unwrap();

    assert_eq!(element, 20i32.to_le_bytes());
    // SAFETY: `payload` is the live 16-byte buffer `i32_array(&[10, 20, 30])` built (a 4-byte count
    // plus three 4-byte elements), so offset 8, where element 1 starts, stays inside that one
    // allocation; the pointer is only compared, never read.
    assert_eq!(element.as_ptr(), unsafe { payload.as_ptr().add(8) });
}

#[test]
fn vector3_elements_use_twelve_contiguous_bytes() {
    let first = [1.0f32, 2.0, 3.0]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect::<Vec<_>>();
    let second = [-4.0f32, 5.5, 6.25]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect::<Vec<_>>();
    let mut payload = 2i32.to_le_bytes().to_vec();
    payload.extend_from_slice(&first);
    payload.extend_from_slice(&second);

    assert_eq!(payload.len(), 4 + 2 * 12);
    assert_eq!(
        array_get_element(&payload, DYNAMIC_TAG_VECTOR3, 1),
        Some(second.clone())
    );

    let replacement = [7.0f32, 8.0, 9.0]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect::<Vec<_>>();
    let updated = array_set_element(&payload, DYNAMIC_TAG_VECTOR3, 0, &replacement).unwrap();
    assert_eq!(
        array_get_element(&updated, DYNAMIC_TAG_VECTOR3, 0),
        Some(replacement)
    );
    assert_eq!(
        array_get_element(&updated, DYNAMIC_TAG_VECTOR3, 1),
        Some(second)
    );
    assert!(array_set_element(&payload, DYNAMIC_TAG_VECTOR3, 0, &[0; 16]).is_none());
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
    let updated = array_set_element(&payload, DYNAMIC_TAG_I32, 1, &99i32.to_le_bytes()).unwrap();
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
    let updated = array_set_element(&payload, DYNAMIC_TAG_STRING, 1, &string_element("z")).unwrap();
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

#[test]
fn insert_grows_fixed_width_elements_at_every_boundary() {
    let payload = i32_array(&[10, 20, 30]);
    // Front, middle and append boundaries all shift the count and splice.
    assert_eq!(
        array_insert_element(&payload, DYNAMIC_TAG_I32, 0, &99i32.to_le_bytes()).unwrap(),
        i32_array(&[99, 10, 20, 30])
    );
    assert_eq!(
        array_insert_element(&payload, DYNAMIC_TAG_I32, 1, &99i32.to_le_bytes()).unwrap(),
        i32_array(&[10, 99, 20, 30])
    );
    let appended =
        array_insert_element(&payload, DYNAMIC_TAG_I32, 3, &99i32.to_le_bytes()).unwrap();
    assert_eq!(appended, i32_array(&[10, 20, 30, 99]));
    assert_eq!(array_len(&appended), Some(4));

    // Growing an empty list is the append boundary at index 0.
    assert_eq!(
        array_insert_element(&i32_array(&[]), DYNAMIC_TAG_I32, 0, &7i32.to_le_bytes()).unwrap(),
        i32_array(&[7])
    );
}

#[test]
fn insert_rejects_out_of_range_null_and_malformed() {
    let payload = i32_array(&[10, 20, 30]);
    // Past the append boundary, negative, and a wrong-width element all fail.
    assert_eq!(
        array_insert_element(&payload, DYNAMIC_TAG_I32, 4, &0i32.to_le_bytes()),
        None
    );
    assert_eq!(
        array_insert_element(&payload, DYNAMIC_TAG_I32, -1, &0i32.to_le_bytes()),
        None
    );
    assert_eq!(
        array_insert_element(&payload, DYNAMIC_TAG_I32, 1, &[1, 2, 3]),
        None
    );
    // A null collection cannot be inserted into.
    assert_eq!(
        array_insert_element(
            &(-1i32).to_le_bytes(),
            DYNAMIC_TAG_I32,
            0,
            &0i32.to_le_bytes()
        ),
        None
    );
}

#[test]
fn insert_grows_variable_width_string_elements() {
    let payload = string_array(&["a", "cc"]);
    let inserted =
        array_insert_element(&payload, DYNAMIC_TAG_STRING, 1, &string_element("bbb")).unwrap();
    assert_eq!(inserted, string_array(&["a", "bbb", "cc"]));
    // Every element is still walkable after the splice.
    assert_eq!(
        array_get_element(&inserted, DYNAMIC_TAG_STRING, 2),
        Some(string_element("cc"))
    );

    // A string element whose prefix disagrees with its length is refused.
    let mut malformed = 4i32.to_le_bytes().to_vec();
    malformed.extend_from_slice(b"ab");
    assert_eq!(
        array_insert_element(&payload, DYNAMIC_TAG_STRING, 1, &malformed),
        None
    );
}

#[test]
fn remove_shrinks_fixed_width_elements() {
    let payload = i32_array(&[10, 20, 30]);
    assert_eq!(
        array_remove_element(&payload, DYNAMIC_TAG_I32, 0).unwrap(),
        i32_array(&[20, 30])
    );
    assert_eq!(
        array_remove_element(&payload, DYNAMIC_TAG_I32, 1).unwrap(),
        i32_array(&[10, 30])
    );
    let tail = array_remove_element(&payload, DYNAMIC_TAG_I32, 2).unwrap();
    assert_eq!(tail, i32_array(&[10, 20]));
    assert_eq!(array_len(&tail), Some(2));

    // Removing the last element yields an empty (not null) collection.
    assert_eq!(
        array_remove_element(&i32_array(&[42]), DYNAMIC_TAG_I32, 0).unwrap(),
        i32_array(&[])
    );

    // Out-of-range and null-collection removals fail.
    assert_eq!(array_remove_element(&payload, DYNAMIC_TAG_I32, 3), None);
    assert_eq!(array_remove_element(&payload, DYNAMIC_TAG_I32, -1), None);
    assert_eq!(
        array_remove_element(&(-1i32).to_le_bytes(), DYNAMIC_TAG_I32, 0),
        None
    );
}

#[test]
fn remove_shrinks_variable_width_string_elements() {
    let payload = string_array(&["a", "bbb", "cc"]);
    let removed = array_remove_element(&payload, DYNAMIC_TAG_STRING, 1).unwrap();
    assert_eq!(removed, string_array(&["a", "cc"]));
    assert_eq!(
        array_get_element(&removed, DYNAMIC_TAG_STRING, 1),
        Some(string_element("cc"))
    );
}

#[test]
fn insert_then_remove_round_trips_the_payload() {
    let payload = string_array(&["a", "cc"]);
    let grown =
        array_insert_element(&payload, DYNAMIC_TAG_STRING, 1, &string_element("bbb")).unwrap();
    let shrunk = array_remove_element(&grown, DYNAMIC_TAG_STRING, 1).unwrap();
    assert_eq!(shrunk, payload);
}

#[test]
fn aggregate_elements_use_strict_self_delimited_bodies_for_mutation() {
    let aggregate = |body: &[u8]| {
        let mut encoded = (body.len() as i32).to_le_bytes().to_vec();
        encoded.extend_from_slice(body);
        encoded
    };
    let first = aggregate(&[1, 2, 3, 4]);
    let second = aggregate(&[5, 6]);
    let mut payload = 2i32.to_le_bytes().to_vec();
    payload.extend_from_slice(&first);
    payload.extend_from_slice(&second);

    assert_eq!(
        array_get_element(&payload, DYNAMIC_TAG_AGGREGATE, 1),
        Some(second.clone())
    );
    let replacement = aggregate(&[9, 8, 7]);
    let updated = array_set_element(&payload, DYNAMIC_TAG_AGGREGATE, 0, &replacement).unwrap();
    assert_eq!(
        array_get_element(&updated, DYNAMIC_TAG_AGGREGATE, 0),
        Some(replacement.clone())
    );
    let inserted =
        array_insert_element(&updated, DYNAMIC_TAG_AGGREGATE, 1, &aggregate(&[0])).unwrap();
    assert_eq!(array_len(&inserted), Some(3));
    assert_eq!(
        array_remove_element(&inserted, DYNAMIC_TAG_AGGREGATE, 1),
        Some(updated)
    );

    assert!(
        array_set_element(&payload, DYNAMIC_TAG_AGGREGATE, 0, &(-1i32).to_le_bytes()).is_none()
    );
    let mut truncated = 4i32.to_le_bytes().to_vec();
    truncated.extend_from_slice(&[1, 2]);
    assert!(array_insert_element(&payload, DYNAMIC_TAG_AGGREGATE, 0, &truncated).is_none());
}
