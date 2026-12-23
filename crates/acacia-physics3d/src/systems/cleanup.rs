use acacia_core::Entity;
use acacia_ecs::query::filter::Without;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, Deactivated, IncludeInactive};
use acacia_physics_core::inspection::{PhysicsDimension, PhysicsInspectionState, PhysicsPhase, PhysicsPhaseGuard};

use crate::components::{Collider3D, Rigidbody3D};
use crate::resources::PhysicsWorld3D;

/// Runs before PhysicsSync. Keeps authored rigidbodies and fixed bodies owned
/// by bare colliders alive, removes bodies whose ECS physics entity is no
/// longer active, and takes out colliders that were disabled or left the
/// active set so they stop colliding while the body stays. State kept for a
/// body that isn't built stays as long as the entity has its rigidbody, active
/// or not.
pub fn physics_cleanup_3d(
    bodies: Query<(Entity, &Rigidbody3D), Active>,
    rigidbodies: Query<(Entity, &Rigidbody3D), IncludeInactive>,
    bare_colliders: Query<(Entity, &Collider3D), Active, Without<Rigidbody3D>>,
    deactivated_colliders: Query<Entity, IncludeInactive, Deactivated<Collider3D>>,
    mut physics_world: ResMut<PhysicsWorld3D>,
    inspection: Option<Res<PhysicsInspectionState>>,
) {
    let _phase = PhysicsPhaseGuard::begin(inspection.as_deref(), PhysicsDimension::Dim3, PhysicsPhase::Cleanup);
    let bodies = bodies.iter().map(|(entity, _rb)| entity);
    let bare_colliders = bare_colliders.iter().map(|(entity, _collider)| entity);
    physics_world.cleanup_dead(&mut bodies.chain(bare_colliders));
    physics_world.retain_unbuilt_bodies(rigidbodies.iter().map(|(_, (entity, _rb))| entity));
    for (_, entity) in deactivated_colliders.iter() {
        physics_world.remove_collider(entity);
    }
}
