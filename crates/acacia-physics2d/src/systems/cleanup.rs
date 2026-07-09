//! Drop rapier bodies / colliders for entities that no longer carry a
//! `Rigidbody2D` (despawn or component-remove).

use acacia_core::Entity;
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::query::filter::Without;
use acacia_ecs::system::param::{Query, ResMut};
use acacia_ecs::{Active, World};
use hashbrown::HashSet;

use crate::components::{Collider2D, Rigidbody2D};
use crate::resources::PhysicsWorlds2D;

pub fn physics_cleanup_2d(
    bodies: Query<(Entity, &Rigidbody2D), Active>,
    child_colliders: Query<(Entity, &Collider2D, &Parent), (Without<Rigidbody2D>, Active)>,
    mut worlds: ResMut<PhysicsWorlds2D>,
) {
    let alive = worlds.cleanup_live_entities_mut();
    for (entity, _rb) in bodies.iter() {
        alive.insert(entity);
    }
    // Treat compound-collider child entities as alive too — they aren't bodies
    // but they own a rapier collider that must not be cleaned up just because
    // they don't have a `Rigidbody2D`.
    for (entity, _c, _p) in child_colliders.iter() {
        alive.insert(entity);
    }
    worlds.cleanup_dead_all();
}

/// `&mut World` variant used by `App::physics2d_simulate`.
pub fn cleanup_2d_exclusive(world: &mut World) {
    let mut worlds = world
        .remove_resource::<PhysicsWorlds2D>()
        .expect("PhysicsWorlds2D resource not found");
    collect_live_physics_entities_into(world, worlds.cleanup_live_entities_mut());
    worlds.cleanup_dead_all();
    world.insert_resource(worlds);
}

/// Walk archetypes for entities that physics2d cares about: those carrying a
/// `Rigidbody2D` (bodies), and those carrying `Collider2D + Parent` without a
/// `Rigidbody2D` (compound child colliders). Mirrors the pattern at
/// crates/acacia-ecs/src/transform2d.rs:130-136.
fn collect_live_physics_entities_into(world: &World, alive: &mut HashSet<Entity>) {
    use acacia_core::ComponentTypeId;
    let rb_tid = ComponentTypeId::of::<Rigidbody2D>();
    let collider_tid = ComponentTypeId::of::<Collider2D>();
    let parent_tid = ComponentTypeId::of::<Parent>();
    let disabled_tid = ComponentTypeId::of::<acacia_ecs::Disabled>();
    let disabled_by_parent_tid = ComponentTypeId::of::<acacia_ecs::DisabledByParent>();
    for table in world.archetypes().tables_iter() {
        if table.has_component(disabled_tid) || table.has_component(disabled_by_parent_tid) {
            continue;
        }
        let has_rb = table.has_component(rb_tid);
        let is_compound_child =
            !has_rb && table.has_component(collider_tid) && table.has_component(parent_tid);
        if has_rb || is_compound_child {
            for e in table.entities() {
                alive.insert(*e);
            }
        }
    }
}
