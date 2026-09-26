//! Drop rapier bodies and colliders whose ECS physics entity is no longer active.

use acacia_core::Entity;
use acacia_ecs::query::filter::Without;
use acacia_ecs::system::param::{Query, ResMut};
use acacia_ecs::{Active, IncludeInactive, World};
use hashbrown::HashSet;

use crate::components::{Collider2D, Rigidbody2D};
use crate::resources::PhysicsWorlds2D;

pub fn physics_cleanup_2d(
    bodies: Query<(Entity, &Rigidbody2D), Active>,
    bare_colliders: Query<(Entity, &Collider2D), Active, Without<Rigidbody2D>>,
    mut worlds: ResMut<PhysicsWorlds2D>,
) {
    let alive = worlds.cleanup_live_entities_mut();
    for (entity, _rb) in bodies.iter() {
        alive.insert(entity);
    }
    for (entity, _collider) in bare_colliders.iter() {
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
/// `Rigidbody2D` (bodies), and bare `Collider2D` entities. Mirrors the pattern at
/// crates/acacia-ecs/src/transform2d.rs:130-136.
fn collect_live_physics_entities_into(world: &World, alive: &mut HashSet<Entity>) {
    use acacia_core::ComponentTypeId;
    let rb_tid = ComponentTypeId::of::<Rigidbody2D>();
    let collider_tid = ComponentTypeId::of::<Collider2D>();
    let disabled_tid = ComponentTypeId::of::<acacia_ecs::Disabled>();
    for table in world.archetypes().tables(IncludeInactive) {
        if table.has_component(disabled_tid) {
            continue;
        }
        let has_rb = table.has_component(rb_tid);
        let has_bare_collider = !has_rb && table.has_component(collider_tid);
        if has_rb || has_bare_collider {
            for (_, e) in table.rows(IncludeInactive) {
                if world.is_active_in_hierarchy(e) {
                    alive.insert(e);
                }
            }
        }
    }
}
