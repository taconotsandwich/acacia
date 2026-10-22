use super::*;

#[test]
fn layer_mask_bit_set_decodes_each_bit_u32_safe() {
    // Low bits decode straightforwardly.
    assert!(layer_mask_bit_set("5", 0));
    assert!(!layer_mask_bit_set("5", 1));
    assert!(layer_mask_bit_set("5", 2));
    // The high bit (bit 31) overflows `i32`; the decode stays in `u32` so it
    // round-trips. `2147483648` == 1 << 31.
    assert!(layer_mask_bit_set("2147483648", 31));
    assert!(!layer_mask_bit_set("2147483648", 30));
    // u32::MAX has every bit set.
    assert!(layer_mask_bit_set("4294967295", 0));
    assert!(layer_mask_bit_set("4294967295", 31));
    // Out-of-range bits and malformed masks read as clear.
    assert!(!layer_mask_bit_set("5", 32));
    assert!(!layer_mask_bit_set("5", -1));
    assert!(!layer_mask_bit_set("not-a-number", 0));
}

#[test]
fn array_path_strips_only_a_trailing_index_suffix() {
    // Element rows arrive as "field[i]"; the bare array path drops the suffix.
    assert_eq!(array_path_from_field_key("waypoints[2]"), "waypoints");
    // Header rows already carry the bare name and pass through untouched.
    assert_eq!(array_path_from_field_key("waypoints"), "waypoints");
    // Only the trailing index is removed, so nested paths keep their indices.
    assert_eq!(
        array_path_from_field_key("path[0].points[3]"),
        "path[0].points"
    );
    assert_eq!(
        array_path_from_field_key("dictionary_targets[2].Value"),
        "dictionary_targets"
    );
    assert_eq!(
        array_path_from_field_key("aggregate_targets[1].Holder.Target"),
        "aggregate_targets"
    );
}

#[test]
fn array_op_maps_insert_and_remove() {
    assert_eq!(
        component_array_op_from("insert", -1),
        Some(ComponentArrayOp::Insert)
    );
    // Insert ignores the index entirely (it always appends).
    assert_eq!(
        component_array_op_from("insert", 5),
        Some(ComponentArrayOp::Insert)
    );
    assert_eq!(
        component_array_op_from("remove", 2),
        Some(ComponentArrayOp::Remove(2))
    );
}

#[test]
fn array_op_maps_moves_and_guards_top_of_list() {
    assert_eq!(
        component_array_op_from("move-up", 2),
        Some(ComponentArrayOp::Move { from: 2, to: 1 })
    );
    assert_eq!(
        component_array_op_from("move-down", 2),
        Some(ComponentArrayOp::Move { from: 2, to: 3 })
    );
    // Move-up at the top of the list is a no-op (the session guards the
    // bottom; the row count is not available to guard it in the wire).
    assert_eq!(component_array_op_from("move-up", 0), None);
}

#[test]
fn array_op_rejects_unknown_op_and_negative_positional_index() {
    assert_eq!(component_array_op_from("shuffle", 0), None);
    assert_eq!(component_array_op_from("remove", -1), None);
    assert_eq!(component_array_op_from("move-down", -1), None);
}
