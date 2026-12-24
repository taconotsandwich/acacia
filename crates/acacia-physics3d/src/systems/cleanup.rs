use acacia_core::Entity;
use acacia_ecs::query::filter::Without;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, Deactivated, IncludeInactive};
use acacia_physics_core::inspection::{PhysicsDimension, PhysicsInspectionState, PhysicsPhase, PhysicsPhaseGuard};

use crate::components::{Collider3D, Joint3D, Rigidbody3D};
use crate::resources::PhysicsWorld3D;

/// Runs before PhysicsSync. Keeps authored rigidbodies and fixed bodies owned
/// by bare colliders alive, removes bodies whose ECS physics entity is no
/// longer active and joints whose `Joint3D` entity is no longer active, and
/// takes out colliders that were disabled or left the active set so they stop
/// colliding while the body stays. A despawned entity, or one that lost its
/// component, has no row to report it, so the live sets are what take its
/// body or joint out. State kept for a body that isn't built stays as long as
/// the entity has its rigidbody, active or not.
pub fn physics_cleanup_3d(
    bodies: Query<(Entity, &Rigidbody3D), Active>,
    rigidbodies: Query<(Entity, &Rigidbody3D), IncludeInactive>,
    bare_colliders: Query<(Entity, &Collider3D), Active, Without<Rigidbody3D>>,
    joints: Query<(Entity, &Joint3D), Active>,
    deactivated_colliders: Query<Entity, IncludeInactive, Deactivated<Collider3D>>,
    mut physics_world: ResMut<PhysicsWorld3D>,
    inspection: Option<Res<PhysicsInspectionState>>,
) {
    let _phase = PhysicsPhaseGuard::begin(inspection.as_deref(), PhysicsDimension::Dim3, PhysicsPhase::Cleanup);
    let live = physics_world.cleanup_live_entities_mut();
    for (entity, _rb) in bodies.iter() {
        live.bodies.insert(entity);
    }
    for (entity, _collider) in bare_colliders.iter() {
        live.bodies.insert(entity);
    }
    for (entity, _joint) in joints.iter() {
        live.joints.insert(entity);
    }
    physics_world.cleanup_dead_collected();
    physics_world.retain_unbuilt_bodies(rigidbodies.iter().map(|(_, (entity, _rb))| entity));
    for (_, entity) in deactivated_colliders.iter() {
        physics_world.remove_collider(entity);
    }
}

#[cfg(test)]
#[path = "../tests/systems/cleanup/mod.rs"]
mod tests;
