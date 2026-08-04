use acacia_core::Entity;
use acacia_ecs::query::filter::Without;
use acacia_ecs::system::param::{Query, ResMut};
use acacia_ecs::Active;

use crate::components::{Collider3D, Rigidbody3D};
use crate::resources::PhysicsWorld3D;

/// Runs before PhysicsSync. Keeps authored rigidbodies and fixed bodies owned
/// by bare colliders alive, and removes bodies whose ECS physics entity is no
/// longer active.
pub fn physics_cleanup(
    bodies: Query<(Entity, &Rigidbody3D), Active>,
    bare_colliders: Query<(Entity, &Collider3D), (Without<Rigidbody3D>, Active)>,
    mut physics_world: ResMut<PhysicsWorld3D>,
) {
    let bodies = bodies.iter().map(|(entity, _rb)| entity);
    let bare_colliders = bare_colliders.iter().map(|(entity, _collider)| entity);
    physics_world.cleanup_dead(&mut bodies.chain(bare_colliders));
}
