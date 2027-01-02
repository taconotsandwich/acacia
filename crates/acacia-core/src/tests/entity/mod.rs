use super::*;
use crate::engine::EntityBits;

#[test]
fn entity_round_trip() {
    let e = Entity::new(42, 7);
    assert_eq!(e.index(), 42);
    assert_eq!(e.generation(), 7);
}

#[test]
fn entity_round_trip_max_values() {
    let e = Entity::new(u32::MAX, u32::MAX);
    assert_eq!(e.index(), u32::MAX);
    assert_eq!(e.generation(), u32::MAX);
}

#[test]
fn placeholder_has_generation_zero() {
    assert_eq!(Entity::PLACEHOLDER.generation(), 0);
    assert_eq!(Entity::PLACEHOLDER.index(), u32::MAX);
}

#[test]
fn same_index_different_generation_not_equal() {
    let a = Entity::new(1, 1);
    let b = Entity::new(1, 2);
    assert_ne!(a, b);
}

#[test]
fn placeholder_is_not_a_valid_entity() {
    // A live entity always has generation >= 1, so PLACEHOLDER (gen=0) never
    // collides with a real entity.
    let live = Entity::new(u32::MAX, 1);
    assert_ne!(live, Entity::PLACEHOLDER);
}
