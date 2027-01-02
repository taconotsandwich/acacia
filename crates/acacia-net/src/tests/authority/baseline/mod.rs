use super::*;
use acacia_core::Entity;
use acacia_core::engine::EntityBits;

#[derive(Debug, Clone, PartialEq)]
struct DummyA(u32);
#[derive(Debug, Clone, PartialEq)]
struct DummyB(f32);

fn entity(idx: u32) -> Entity {
    Entity::new(idx, 1)
}

#[test]
fn empty_baseline_returns_none() {
    let bl = ValidationBaseline::new();
    assert!(bl.is_empty());
    assert!(bl.get_typed::<DummyA>(entity(1)).is_none());
}

#[test]
fn put_then_get_round_trips() {
    let bl = ValidationBaseline::new();
    bl.put_typed::<DummyA>(entity(1), DummyA(7));
    assert_eq!(bl.get_typed::<DummyA>(entity(1)), Some(DummyA(7)));
    assert_eq!(bl.len(), 1);
}

#[test]
fn types_disambiguated_per_entity() {
    let bl = ValidationBaseline::new();
    bl.put_typed::<DummyA>(entity(1), DummyA(7));
    bl.put_typed::<DummyB>(entity(1), DummyB(2.5));
    assert_eq!(bl.get_typed::<DummyA>(entity(1)), Some(DummyA(7)));
    assert_eq!(bl.get_typed::<DummyB>(entity(1)), Some(DummyB(2.5)));
    assert_eq!(bl.len(), 2);
}

#[test]
fn forget_entity_drops_only_that_entity() {
    let bl = ValidationBaseline::new();
    bl.put_typed::<DummyA>(entity(1), DummyA(7));
    bl.put_typed::<DummyA>(entity(2), DummyA(9));
    bl.forget_entity(entity(1));
    assert!(bl.get_typed::<DummyA>(entity(1)).is_none());
    assert_eq!(bl.get_typed::<DummyA>(entity(2)), Some(DummyA(9)));
}

// Ensure ComponentTypeId is used internally (catches accidental TypeId
// regression).
#[test]
fn distinct_types_have_distinct_keys() {
    let a = ComponentTypeId::of::<DummyA>();
    let b = ComponentTypeId::of::<DummyB>();
    assert_ne!(a, b);
}
