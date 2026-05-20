//! Drop rapier bodies / colliders for entities that no longer carry a
//! `Rigidbody2D` (despawn or component-remove).

use acacia_core::Entity;
use acacia_ecs::system::param::{Query, ResMut};
use acacia_ecs::World;
use hashbrown::HashSet;

use crate::components::Rigidbody2D;
use crate::resources::PhysicsWorlds2D;

pub fn physics_cleanup_2d(
    query: Query<(Entity, &Rigidbody2D)>,
    mut worlds: ResMut<PhysicsWorlds2D>,
) {
    let mut alive: HashSet<Entity> = HashSet::new();
    for (entity, _rb) in query.iter() {
        alive.insert(entity);
    }
    for (_, world) in worlds.iter_mut() {
        world.cleanup_dead(&alive);
    }
}

/// `&mut World` variant used by `App::physics2d_simulate`.
pub fn cleanup_2d_exclusive(world: &mut World) {
    let alive = collect_live_rigidbody_entities(world);
    let worlds = world.resource_mut::<PhysicsWorlds2D>();
    for (_, w) in worlds.iter_mut() {
        w.cleanup_dead(&alive);
    }
}

/// Walk archetypes for entities currently holding a `Rigidbody2D`. Mirrors
/// the pattern at crates/acacia-ecs/src/transform2d.rs:130-136.
fn collect_live_rigidbody_entities(world: &World) -> HashSet<Entity> {
    use acacia_core::ComponentTypeId;
    let rb_tid = ComponentTypeId::of::<Rigidbody2D>();
    let mut alive = HashSet::new();
    for table in world.archetypes().tables_iter() {
        if table.has_component(rb_tid) {
            for e in table.entities() {
                alive.insert(*e);
            }
        }
    }
    alive
}
