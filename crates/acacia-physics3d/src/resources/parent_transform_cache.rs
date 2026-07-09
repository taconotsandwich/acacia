use acacia_core::Entity;
use acacia_ecs::{GlobalTransform3D, Resource};
use hashbrown::HashMap;

/// Snapshot of global transforms captured immediately before physics writeback.
///
/// Writeback mutates child `GlobalTransform3D` values, so parent globals are
/// captured in a resource first. This lets bodies under non-physics parents
/// write a parent-relative local transform without aliasing queries.
#[derive(Default)]
pub struct PhysicsParentTransformCache3D {
    globals: HashMap<Entity, GlobalTransform3D>,
}

impl Resource for PhysicsParentTransformCache3D {}

impl PhysicsParentTransformCache3D {
    pub fn clear(&mut self) {
        self.globals.clear();
    }

    pub fn insert(&mut self, entity: Entity, transform: GlobalTransform3D) {
        self.globals.insert(entity, transform);
    }

    pub fn get(&self, entity: Entity) -> Option<&GlobalTransform3D> {
        self.globals.get(&entity)
    }
}
