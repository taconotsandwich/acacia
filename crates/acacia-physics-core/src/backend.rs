//! Backend-agnostic physics tracking primitives.

use acacia_core::Entity;
use hashbrown::HashSet;

/// Active ECS entities kept alive across a backend `cleanup_dead` pass.
#[derive(Debug, Default)]
pub struct PhysicsLiveEntities {
    pub bodies: HashSet<Entity>,
    pub joints: HashSet<Entity>,
}

impl PhysicsLiveEntities {
    /// Empty both liveness sets while retaining allocated capacity.
    pub fn clear(&mut self) {
        self.bodies.clear();
        self.joints.clear();
    }
}
