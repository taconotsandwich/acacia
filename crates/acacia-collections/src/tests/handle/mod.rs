use super::*;
use std::collections::HashMap;

#[test]
fn a_slot_never_returns_to_generation_zero() {
    assert_eq!(next_generation(FIRST_GENERATION), 2);
    assert_eq!(next_generation(u32::MAX), FIRST_GENERATION);
}

#[test]
fn spatial_handle_roundtrip() {
    let h = SpatialHandle::new(42, 7);
    assert_eq!(h.index(), 42);
    assert_eq!(h.generation(), 7);
}

#[test]
fn bvh_handle_roundtrip() {
    let h = BvhHandle::new(99, 3);
    assert_eq!(h.index(), 99);
    assert_eq!(h.generation(), 3);
}

#[test]
fn spatial_handle_equality_and_hash() {
    let a = SpatialHandle::new(1, 2);
    let b = SpatialHandle::new(1, 2);
    assert_eq!(a, b);

    let mut map = HashMap::new();
    map.insert(a, "value");
    assert_eq!(map.get(&b), Some(&"value"));
}

#[test]
fn bvh_handle_equality_and_hash() {
    let a = BvhHandle::new(5, 1);
    let b = BvhHandle::new(5, 1);
    assert_eq!(a, b);

    let mut map = HashMap::new();
    map.insert(a, "value");
    assert_eq!(map.get(&b), Some(&"value"));
}

#[test]
fn handles_differ_by_generation() {
    let a = SpatialHandle::new(1, 0);
    let b = SpatialHandle::new(1, 1);
    assert_ne!(a, b);
}

#[test]
fn handles_differ_by_index() {
    let a = SpatialHandle::new(0, 5);
    let b = SpatialHandle::new(1, 5);
    assert_ne!(a, b);
}

#[test]
fn raw_parts_round_trip() {
    let s = SpatialHandle::from_raw_parts(12, 34);
    assert_eq!(s.into_raw_parts(), (12, 34));

    let b = BvhHandle::from_raw_parts(56, 78);
    assert_eq!(b.into_raw_parts(), (56, 78));
}
