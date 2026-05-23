//! Per-component baseline storage for the validation pipeline.
//!
//! Validators compare a candidate (the current tick's component value)
//! against the previous tick's value (the "baseline"). The pipeline keeps
//! one baseline per `(Entity, ComponentTypeId)` tuple. After a tick where
//! the validator accepts (or clamps / rejects), the resulting value is
//! recorded as the next tick's baseline.

use std::any::Any;
use std::collections::HashMap;
use std::sync::Mutex;

use acacia_core::{ComponentTypeId, Entity, Resource};

/// Type-erased boxed baseline value. Each entry is `Box<dyn Any +
/// Send + Sync>`; the concrete type is `T: NetworkValidator + Clone`.
type BaselineCell = Box<dyn Any + Send + Sync>;

/// Resource that stores the previous tick's value of every validated
/// component, keyed by `(Entity, ComponentTypeId)`.
///
/// Interior mutability: the validation pipeline reads + writes baselines
/// inside an exclusive system. Validator runners receive a shared
/// reference to this resource and use `Mutex` internally so individual
/// validators don't need `&mut Self`.
pub struct ValidationBaseline {
    inner: Mutex<HashMap<(Entity, ComponentTypeId), BaselineCell>>,
}

impl ValidationBaseline {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(HashMap::new()),
        }
    }

    /// Retrieve a baseline value for `T` on `entity`, if any.
    pub fn get_typed<T>(&self, entity: Entity) -> Option<T>
    where
        T: Clone + 'static + Send + Sync,
    {
        let map = self.inner.lock().expect("ValidationBaseline poisoned");
        let key = (entity, ComponentTypeId::of::<T>());
        map.get(&key)
            .and_then(|cell| cell.downcast_ref::<T>().cloned())
    }

    /// Write a baseline value for `T` on `entity`.
    pub fn put_typed<T>(&self, entity: Entity, value: T)
    where
        T: 'static + Send + Sync,
    {
        let mut map = self.inner.lock().expect("ValidationBaseline poisoned");
        let key = (entity, ComponentTypeId::of::<T>());
        map.insert(key, Box::new(value));
    }

    /// Forget all baselines for an entity (e.g. on despawn). Tests use
    /// this; production wiring would call this from the entity-despawn
    /// path once that lifecycle exists.
    pub fn forget_entity(&self, entity: Entity) {
        let mut map = self.inner.lock().expect("ValidationBaseline poisoned");
        map.retain(|(e, _), _| *e != entity);
    }

    /// Number of stored baseline cells. Useful in tests.
    pub fn len(&self) -> usize {
        self.inner
            .lock()
            .expect("ValidationBaseline poisoned")
            .len()
    }

    /// True when no baselines are stored.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl Default for ValidationBaseline {
    fn default() -> Self {
        Self::new()
    }
}

// Marker only: `BaselineCell` is `Box<dyn Any + Send + Sync>` so the map
// is itself `Send + Sync`. The `Mutex` adds the interior mutability.
impl Resource for ValidationBaseline {}

// We do not need `unsafe impl Send + Sync` -- `Any + Send + Sync` already
// gives us both.

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::Entity;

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
}
