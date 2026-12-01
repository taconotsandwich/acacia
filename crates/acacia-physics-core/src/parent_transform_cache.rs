use acacia_core::Entity;
use acacia_ecs::Resource;
use hashbrown::HashMap;

/// Pre-writeback snapshot of parent global transforms used to compute
/// parent-relative local transforms without aliasing ECS queries.
pub struct PhysicsParentTransformCache<T> {
    globals: HashMap<Entity, T>,
}

impl<T> Default for PhysicsParentTransformCache<T> {
    fn default() -> Self {
        Self {
            globals: HashMap::new(),
        }
    }
}

impl<T: Send + Sync + 'static> Resource for PhysicsParentTransformCache<T> {}

impl<T> PhysicsParentTransformCache<T> {
    pub fn clear(&mut self) {
        self.globals.clear();
    }

    pub fn insert(&mut self, entity: Entity, transform: T) {
        self.globals.insert(entity, transform);
    }

    pub fn get(&self, entity: Entity) -> Option<&T> {
        self.globals.get(&entity)
    }
}
