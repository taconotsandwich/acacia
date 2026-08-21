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
#[path = "../tests/authority/baseline/mod.rs"]
mod tests;
