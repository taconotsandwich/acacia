//! Sync ECS data → physics backend. Per-world routing via `Rigidbody2D.world`.

use acacia_core::{Entity, Resource};
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::query::filter::{Changed, Without};
use acacia_ecs::system::param::Query;
use acacia_ecs::{Active, GlobalTransform2D, LocalTransform2D};
use hashbrown::HashMap;

use crate::components::{
    Collider2D, ColliderProps2D, PrevGlobalTransform2D, Rigidbody2D, WorldId2D,
};
use crate::layers::Layers2D;
use crate::resources::PhysicsWorlds2D;

mod exclusive;
mod scheduled;

pub(crate) use exclusive::collect_world_ids;
pub use exclusive::sync_2d_exclusive;
#[cfg(test)]
pub(crate) use exclusive::{
    collect_child_collider_snapshots_into, collect_interpolation_toggles_into,
    collect_parent_map_into, collect_rigidbody_snapshots_into,
};
pub(crate) use scheduled::apply_collision_matrix_2d_exclusive;
pub use scheduled::{apply_collision_matrix_2d, physics_sync_2d};

/// Maximum depth we walk when resolving a child collider's owning body via
/// the `Parent` chain. Bounded to keep sync deterministic and to refuse to
/// chase malformed cycles silently.
const MAX_PARENT_CHAIN_DEPTH: usize = 32;

/// Snapshot of an entity's sync-relevant components captured before mutating
/// the world. Built upfront so the query borrow is released before we touch
/// `PhysicsWorlds2D` mutably.
pub(crate) type RigidbodySnapshot2D = (
    Entity,
    Rigidbody2D,
    GlobalTransform2D,
    Option<Collider2D>,
    Option<ColliderProps2D>,
    Option<Layers2D>,
);

type ChildColliderSnapshot2D = (
    Entity,
    Collider2D,
    Option<ColliderProps2D>,
    Option<Layers2D>,
    Option<Entity>,
    LocalTransform2D,
    GlobalTransform2D,
);

#[derive(Default)]
pub struct PhysicsSyncScratch2D {
    routing: Vec<RigidbodySnapshot2D>,
    child_colliders: Vec<ChildColliderSnapshot2D>,
    parent_map: HashMap<Entity, Entity>,
    body_world_map: HashMap<Entity, WorldId2D>,
    stale_migrations: Vec<(WorldId2D, Entity)>,
    interpolation_changes: Vec<(Entity, PrevGlobalTransform2D)>,
}

impl Resource for PhysicsSyncScratch2D {}

impl PhysicsSyncScratch2D {
    fn rebuild_body_world_map(&mut self) {
        populate_body_world_map_from_routing(&self.routing, &mut self.body_world_map);
    }

    fn migrate_or_drop_stale_handles(&mut self, worlds: &mut PhysicsWorlds2D) {
        migrate_or_drop_stale_handles(worlds, &self.body_world_map, &mut self.stale_migrations);
    }
}

type SyncQuery<'w> = Query<
    'w,
    (
        Entity,
        &'static Rigidbody2D,
        &'static GlobalTransform2D,
        Option<&'static Collider2D>,
        Option<&'static ColliderProps2D>,
        Option<&'static Layers2D>,
    ),
    Active,
>;

type ChangedColliderQuery<'w> = Query<
    'w,
    (
        Entity,
        &'static Rigidbody2D,
        &'static Collider2D,
        Option<&'static ColliderProps2D>,
        Option<&'static Layers2D>,
    ),
    Active,
    Changed<Collider2D>,
>;

/// Snapshot of a `Collider2D` (no `Rigidbody2D`) entity.
type ChildColliderQuery2D<'w> = Query<
    'w,
    (
        Entity,
        &'static Collider2D,
        Option<&'static ColliderProps2D>,
        Option<&'static Layers2D>,
        Option<&'static GlobalTransform2D>,
        Option<&'static Parent>,
        Option<&'static LocalTransform2D>,
    ),
    Active,
    Without<Rigidbody2D>,
>;

type ParentQuery<'w> = Query<'w, (Entity, &'static Parent), Active>;
type RigidbodyWorldQuery<'w> = Query<'w, (Entity, &'static Rigidbody2D), Active>;
type PhysicsSyncQueries<'w> = (
    SyncQuery<'w>,
    ChangedColliderQuery<'w>,
    ChildColliderQuery2D<'w>,
    ParentQuery<'w>,
    RigidbodyWorldQuery<'w>,
);

/// Walk the `Parent` chain starting from `start` (the child collider's
/// immediate parent) until we find an entity with a `Rigidbody2D`. Returns
/// `(body_entity, body_world)`.
///
/// Iterative, bounded by `MAX_PARENT_CHAIN_DEPTH` to avoid runaway traversal
/// on malformed cycles. Returns `None` if no ancestor has a `Rigidbody2D`
/// within that depth.
fn resolve_owning_body(
    start: Entity,
    parent_map: &HashMap<Entity, Entity>,
    body_world_map: &HashMap<Entity, WorldId2D>,
) -> Option<(Entity, WorldId2D)> {
    let mut current = start;
    for _ in 0..MAX_PARENT_CHAIN_DEPTH {
        if let Some(world) = body_world_map.get(&current) {
            return Some((current, *world));
        }
        match parent_map.get(&current) {
            Some(parent) => current = *parent,
            None => return None,
        }
    }
    None
}

/// For each entity in `routing`, if any world OTHER than `rb.world` is still
/// holding a rapier handle for that entity, drop it. Bounded work because we
/// iterate over rapier handle counts, not entity counts.
fn populate_body_world_map_from_routing(
    routing: &[RigidbodySnapshot2D],
    out: &mut HashMap<Entity, WorldId2D>,
) {
    out.clear();
    out.extend(routing.iter().map(|(e, rb, _, _, _, _)| (*e, rb.world)));
}

fn migrate_or_drop_stale_handles(
    worlds: &mut PhysicsWorlds2D,
    want: &HashMap<Entity, WorldId2D>,
    to_remove: &mut Vec<(WorldId2D, Entity)>,
) {
    to_remove.clear();
    for (wid, w) in worlds.iter() {
        for e in w.tracked_entities() {
            if let Some(target) = want.get(&e) {
                if target != wid {
                    to_remove.push((*wid, e));
                }
            }
        }
    }
    for (wid, e) in to_remove.drain(..) {
        if let Some(w) = worlds.get_mut(wid) {
            w.remove_body(e);
        }
    }
}

fn remove_entity_from_other_worlds(
    worlds: &mut PhysicsWorlds2D,
    target_world: WorldId2D,
    entity: Entity,
    to_remove: &mut Vec<(WorldId2D, Entity)>,
) {
    to_remove.clear();
    for (world_id, world) in worlds.iter() {
        if *world_id != target_world && (world.has_body(entity) || world.has_collider(entity)) {
            to_remove.push((*world_id, entity));
        }
    }
    for (world_id, entity) in to_remove.drain(..) {
        if let Some(world) = worlds.get_mut(world_id) {
            world.remove_body(entity);
        }
    }
}

#[cfg(test)]
#[path = "../tests/systems/sync/mod.rs"]
mod tests;
