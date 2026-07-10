use acacia_core::Entity;
use acacia_ecs::system::param::{Query, ResMut};
use acacia_ecs::Active;

use crate::components::Rigidbody3D;
use crate::resources::PhysicsWorld3D;

/// Runs before PhysicsSync. Finds entities that are tracked by PhysicsWorld3D
/// but no longer have a Rigidbody3D component (e.g. they were despawned), and
/// removes their bodies from the backend. This prevents orphaned bodies and
/// ensures Exit events are emitted for any active collision/trigger pairs.
pub fn physics_cleanup(
    query: Query<(Entity, &Rigidbody3D), Active>,
    mut physics_world: ResMut<PhysicsWorld3D>,
) {
    physics_world.cleanup_dead(&mut query.iter().map(|(entity, _rb)| entity));
}
