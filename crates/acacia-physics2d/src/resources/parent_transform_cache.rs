use acacia_core::Entity;
use acacia_ecs::{GlobalTransform2D, Resource};
use hashbrown::HashMap;

/// Snapshot of global transforms captured immediately before physics writeback.
///
/// Writeback mutates child `GlobalTransform2D` values, so parent globals are
/// captured in a resource first. This lets bodies under non-physics parents
/// write a parent-relative local transform without aliasing queries.
#[derive(Default)]
pub struct PhysicsParentTransformCache2D {
    globals: HashMap<Entity, GlobalTransform2D>,
}

impl Resource for PhysicsParentTransformCache2D {}

impl PhysicsParentTransformCache2D {
    pub fn clear(&mut self) {
        self.globals.clear();
    }

    pub fn insert(&mut self, entity: Entity, transform: GlobalTransform2D) {
        self.globals.insert(entity, transform);
    }

    pub fn get(&self, entity: Entity) -> Option<&GlobalTransform2D> {
        self.globals.get(&entity)
    }
}
