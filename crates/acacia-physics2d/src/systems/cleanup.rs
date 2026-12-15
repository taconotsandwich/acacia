//! Drop rapier bodies and colliders whose ECS physics entity is no longer
//! active, and joints whose `Joint2D` entity is no longer active.

use acacia_core::Entity;
use acacia_ecs::query::filter::Without;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, World};
use acacia_physics_core::PhysicsLiveEntities;
use acacia_physics_core::inspection::{PhysicsDimension, PhysicsInspectionState, PhysicsPhase, PhysicsPhaseGuard};

use crate::components::{Collider2D, Joint2D, Rigidbody2D};
use crate::resources::PhysicsWorlds2D;

pub fn physics_cleanup_2d(
    bodies: Query<(Entity, &Rigidbody2D), Active>,
    bare_colliders: Query<(Entity, &Collider2D), Active, Without<Rigidbody2D>>,
    joints: Query<(Entity, &Joint2D), Active>,
    mut worlds: ResMut<PhysicsWorlds2D>,
    inspection: Option<Res<PhysicsInspectionState>>,
) {
    let _phase = PhysicsPhaseGuard::begin(inspection.as_deref(), PhysicsDimension::Dim2, PhysicsPhase::Cleanup);
    let live = worlds.cleanup_live_entities_mut();
    for (entity, _rb) in bodies.iter() {
        live.bodies.insert(entity);
    }
    for (entity, _collider) in bare_colliders.iter() {
        live.bodies.insert(entity);
    }
    for (entity, _joint) in joints.iter() {
        live.joints.insert(entity);
    }
    worlds.cleanup_dead_all();
}

/// `&mut World` variant used by `App::physics_2d_simulate`.
pub fn cleanup_2d_exclusive(world: &mut World) {
    let mut worlds = world
        .remove_resource::<PhysicsWorlds2D>()
        .expect("PhysicsWorlds2D resource not found");
    collect_live_physics_entities_into(world, worlds.cleanup_live_entities_mut());
    worlds.cleanup_dead_all();
    world.insert_resource(worlds);
}

fn collect_live_physics_entities_into(world: &World, live: &mut PhysicsLiveEntities) {
    world.query_each::<Entity, Active, acacia_ecs::query::filter::With<Rigidbody2D>>(|entity| {
        live.bodies.insert(entity);
    });
    world.query_each::<Entity, Active, (acacia_ecs::query::filter::With<Collider2D>, Without<Rigidbody2D>)>(|entity| {
        live.bodies.insert(entity);
    });
    world.query_each::<Entity, Active, acacia_ecs::query::filter::With<Joint2D>>(|entity| {
        live.joints.insert(entity);
    });
}
