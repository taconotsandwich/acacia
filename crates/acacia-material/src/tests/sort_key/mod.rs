use super::*;

#[test]
fn round_trip_zeros() {
    let key = SortKey::encode(0, 0, 0, 0);
    assert_eq!(key.0, 0);
    assert_eq!(key.decode(), (0, 0, 0, 0));
}

#[test]
fn round_trip_max_values() {
    let key = SortKey::encode(u8::MAX, u16::MAX, u16::MAX, (1 << 24) - 1);
    let (layer, order, atlas, entity) = key.decode();
    assert_eq!(layer, u8::MAX);
    assert_eq!(order, u16::MAX);
    assert_eq!(atlas, u16::MAX);
    assert_eq!(entity, (1 << 24) - 1);
}

#[test]
fn round_trip_individual_fields() {
    // Only sort_layer set
    let key = SortKey::encode(42, 0, 0, 0);
    assert_eq!(key.sort_layer(), 42);
    assert_eq!(key.sort_order(), 0);
    assert_eq!(key.atlas_id(), 0);
    assert_eq!(key.entity_index(), 0);

    // Only sort_order set
    let key = SortKey::encode(0, 1000, 0, 0);
    assert_eq!(key.sort_layer(), 0);
    assert_eq!(key.sort_order(), 1000);
    assert_eq!(key.atlas_id(), 0);
    assert_eq!(key.entity_index(), 0);

    // Only atlas_id set
    let key = SortKey::encode(0, 0, 500, 0);
    assert_eq!(key.sort_layer(), 0);
    assert_eq!(key.sort_order(), 0);
    assert_eq!(key.atlas_id(), 500);
    assert_eq!(key.entity_index(), 0);

    // Only entity_index set
    let key = SortKey::encode(0, 0, 0, 123456);
    assert_eq!(key.sort_layer(), 0);
    assert_eq!(key.sort_order(), 0);
    assert_eq!(key.atlas_id(), 0);
    assert_eq!(key.entity_index(), 123456);
}

#[test]
fn round_trip_mixed_values() {
    let key = SortKey::encode(5, 300, 42, 999_999);
    let (layer, order, atlas, entity) = key.decode();
    assert_eq!(layer, 5);
    assert_eq!(order, 300);
    assert_eq!(atlas, 42);
    assert_eq!(entity, 999_999);
}

#[test]
fn entity_index_masked_to_24_bits() {
    // Values above 24 bits should be truncated
    let overflow = (1u32 << 24) + 7; // 16,777,223
    let key = SortKey::encode(0, 0, 0, overflow);
    assert_eq!(key.entity_index(), 7);
}

#[test]
fn ordering_by_sort_layer() {
    let a = SortKey::encode(0, 0, 0, 0);
    let b = SortKey::encode(1, 0, 0, 0);
    let c = SortKey::encode(255, 0, 0, 0);
    assert!(a < b);
    assert!(b < c);
}

#[test]
fn ordering_by_sort_order_within_same_layer() {
    let a = SortKey::encode(5, 0, 0, 0);
    let b = SortKey::encode(5, 100, 0, 0);
    let c = SortKey::encode(5, 65535, 0, 0);
    assert!(a < b);
    assert!(b < c);
}

#[test]
fn ordering_by_atlas_id_within_same_layer_and_order() {
    let a = SortKey::encode(5, 100, 0, 0);
    let b = SortKey::encode(5, 100, 1, 0);
    let c = SortKey::encode(5, 100, 65535, 0);
    assert!(a < b);
    assert!(b < c);
}

#[test]
fn ordering_by_entity_index_as_tiebreaker() {
    let a = SortKey::encode(5, 100, 42, 0);
    let b = SortKey::encode(5, 100, 42, 1);
    let c = SortKey::encode(5, 100, 42, (1 << 24) - 1);
    assert!(a < b);
    assert!(b < c);
}

#[test]
fn sort_layer_dominates_all_other_fields() {
    // Lower layer with max other fields should sort before higher layer with zero fields
    let lower = SortKey::encode(0, u16::MAX, u16::MAX, (1 << 24) - 1);
    let higher = SortKey::encode(1, 0, 0, 0);
    assert!(lower < higher);
}

#[test]
fn sort_order_dominates_atlas_and_entity() {
    let lower = SortKey::encode(5, 0, u16::MAX, (1 << 24) - 1);
    let higher = SortKey::encode(5, 1, 0, 0);
    assert!(lower < higher);
}

#[test]
fn default_is_zero() {
    assert_eq!(SortKey::default(), SortKey(0));
    assert_eq!(SortKey::default().decode(), (0, 0, 0, 0));
}

#[test]
fn accessors_match_decode() {
    let key = SortKey::encode(10, 2000, 300, 40_000);
    let (layer, order, atlas, entity) = key.decode();
    assert_eq!(key.sort_layer(), layer);
    assert_eq!(key.sort_order(), order);
    assert_eq!(key.atlas_id(), atlas);
    assert_eq!(key.entity_index(), entity);
}
