//! Sync ECS data → rapier2d. Per-world routing via `Rigidbody2D.world`.

use acacia_core::{ComponentTypeId, Entity, Resource};
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::query::filter::{Changed, Without};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::tags::CollisionMatrices;
use acacia_ecs::{Active, GlobalTransform2D, LocalTransform2D, World};
use hashbrown::HashMap;

use crate::components::{
    Collider2D, ColliderProps2D, Interpolation2D, PrevGlobalTransform2D, Rigidbody2D, World2DId,
};
use crate::layers::{CollisionMatrix2D, Layers2D};
use crate::resources::PhysicsWorlds2D;

/// Apply the authored 2D collision matrix (published by project settings as
/// the dimension-agnostic [`CollisionMatrices`] bridge resource) into the
/// runtime [`CollisionMatrix2D`] resource consumed by collider construction.
///
/// Runs before `physics_sync_2d` so newly-built rapier colliders pick up the
/// authored layer filtering. The copy is gated on a value comparison, so it
/// is a no-op once the matrices agree and for projects that never authored a
/// matrix (both stay all-collide). When the bridge is absent the runtime
/// matrix is left untouched, preserving its all-collide default. Filtering
/// applies on the next world load — colliders built before a settings change
/// keep their existing interaction groups.
pub fn apply_collision_matrix_2d(
    bridge: Option<Res<CollisionMatrices>>,
    mut matrix: ResMut<CollisionMatrix2D>,
) {
    if let Some(bridge) = bridge {
        if matrix.masks != bridge.matrix_2d {
            *matrix = CollisionMatrix2D::from_masks(bridge.matrix_2d);
        }
    }
}

/// `&mut World` variant of [`apply_collision_matrix_2d`] used by the exclusive
/// `physics2d_simulate` (Script-mode) path, which does not run the scheduled
/// FixedUpdate systems.
pub(crate) fn apply_collision_matrix_2d_exclusive(world: &mut World) {
    let Some(bridge) = world.get_resource::<CollisionMatrices>() else {
        return;
    };
    let target = bridge.matrix_2d;
    if let Some(matrix) = world.get_resource_mut::<CollisionMatrix2D>() {
        if matrix.masks != target {
            matrix.masks = target;
        }
    }
}

/// Maximum depth we walk when resolving a child collider's owning body via
/// the `Parent` chain. Bounded to keep sync deterministic and to refuse to
/// chase malformed cycles silently.
const MAX_PARENT_CHAIN_DEPTH: usize = 32;

/// Snapshot of an entity's sync-relevant components captured before mutating
/// the world. Built upfront so the query borrow is released before we touch
/// `PhysicsWorlds2D` mutably.
pub(crate) type Rigidbody2DSnapshot = (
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
    Entity,
    LocalTransform2D,
);

#[derive(Default)]
pub struct PhysicsSyncScratch2D {
    routing: Vec<Rigidbody2DSnapshot>,
    child_colliders: Vec<ChildColliderSnapshot2D>,
    parent_map: HashMap<Entity, Entity>,
    body_world_map: HashMap<Entity, World2DId>,
    stale_migrations: Vec<(World2DId, Entity)>,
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
    (Changed<Collider2D>, Active),
>;

/// Snapshot of a `Collider2D + Parent` (no `Rigidbody2D`) entity. Mirrors the
/// 3D `ChildColliderQuery` shape, extended with the `LocalTransform2D` so the
/// collider can be positioned in the parent body's local frame.
type ChildColliderQuery2D<'w> = Query<
    'w,
    (
        Entity,
        &'static Collider2D,
        Option<&'static ColliderProps2D>,
        Option<&'static Layers2D>,
        &'static Parent,
        Option<&'static LocalTransform2D>,
    ),
    (Without<Rigidbody2D>, Active),
>;

pub fn physics_sync_2d(
    bodies: SyncQuery<'_>,
    changed_colliders: ChangedColliderQuery<'_>,
    children: ChildColliderQuery2D<'_>,
    parents: Query<(Entity, &'static Parent), Active>,
    rigidbodies: Query<(Entity, &'static Rigidbody2D), Active>,
    mut worlds: ResMut<PhysicsWorlds2D>,
    matrix: Res<CollisionMatrix2D>,
    mut scratch: ResMut<PhysicsSyncScratch2D>,
) {
    let scratch = &mut *scratch;
    // Build routing snapshot first so we can mutate worlds without holding the
    // query borrow across iteration. Per plan "Borrow constraint" note.
    scratch.routing.clear();
    scratch.routing.extend(
        bodies
            .iter()
            .map(|(e, rb, gt, c, p, l)| (e, *rb, *gt, c.cloned(), p.copied(), l.copied())),
    );
    scratch.rebuild_body_world_map();

    // Migration: drop rapier handles whose entity now lives in a different world.
    scratch.migrate_or_drop_stale_handles(&mut worlds);

    let matrix_ref: &CollisionMatrix2D = &matrix;
    for (entity, rb, gt, collider, props, layers) in &scratch.routing {
        let w = worlds.get_or_default(rb.world);
        w.sync_entity(
            *entity,
            rb,
            gt.position,
            gt.rotation,
            collider.as_ref(),
            props.as_ref(),
            layers.as_ref(),
            Some(matrix_ref),
        );
    }

    // Rebuild rapier colliders whose ECS `Collider2D` changed shape.
    for (entity, rb, collider, props, layers) in changed_colliders.iter() {
        let w = worlds.get_or_default(rb.world);
        if w.lookup_collider(entity).is_some() {
            w.rebuild_collider(entity, collider, props, layers, Some(matrix_ref));
        }
    }

    // Walk the parent chain for every `Collider2D + Parent` (no `Rigidbody2D`)
    // entity, attaching its rapier collider to the owning body. Bodies must
    // have been inserted above (same tick), so the second-pass ordering here
    // is intentional. Snapshot first to release the query borrow before we
    // touch `worlds` mutably.
    scratch.child_colliders.clear();
    scratch
        .child_colliders
        .extend(children.iter().map(|(e, c, p, l, parent, lt)| {
            (
                e,
                c.clone(),
                p.copied(),
                l.copied(),
                parent.0,
                lt.copied().unwrap_or_else(LocalTransform2D::identity),
            )
        }));

    // Build hashmaps for parent / rigidbody lookups so the chain walk is O(1)
    // per hop rather than a linear scan over the queries.
    scratch.parent_map.clear();
    scratch
        .parent_map
        .extend(parents.iter().map(|(e, p)| (e, p.0)));
    scratch.body_world_map.clear();
    scratch
        .body_world_map
        .extend(rigidbodies.iter().map(|(e, rb)| (e, rb.world)));

    for (entity, collider, props, layers, immediate_parent, lt) in &scratch.child_colliders {
        let Some((body_entity, body_world)) = resolve_owning_body(
            *immediate_parent,
            &scratch.parent_map,
            &scratch.body_world_map,
        ) else {
            tracing::warn!(
                "Collider2D child entity {:?} has no Rigidbody2D ancestor — skipping",
                entity
            );
            continue;
        };

        // Route to the body's world. `Rigidbody2D.world` is the source of
        // truth — a child collider always belongs to the same world as its
        // owning body, never the registry's `default_gravity` world.
        let w = worlds.get_or_default(body_world);
        let Some(body_handle) = w.lookup_body(body_entity) else {
            // Body's rapier insertion hasn't happened yet (e.g. body entity
            // appeared this same tick but routing missed it). Re-try next tick.
            continue;
        };

        w.sync_child_collider(
            *entity,
            body_handle,
            collider,
            props.as_ref(),
            layers.as_ref(),
            lt.position,
            lt.rotation,
            Some(matrix_ref),
        );
    }
}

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
    body_world_map: &HashMap<Entity, World2DId>,
) -> Option<(Entity, World2DId)> {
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

/// `&mut World` variant used by `App::physics2d_simulate`.
pub fn sync_2d_exclusive(world: &mut World) {
    // Pull the authored matrix from the settings bridge before reading the
    // runtime matrix below, so the manual Script-mode path filters with the
    // same layers as the scheduled FixedUpdate path.
    apply_collision_matrix_2d_exclusive(world);
    let mut scratch = world
        .remove_resource::<PhysicsSyncScratch2D>()
        .unwrap_or_default();
    collect_rigidbody_snapshots_into(world, &mut scratch.routing);
    collect_child_collider_snapshots_into(world, &mut scratch.child_colliders);
    collect_parent_map_into(world, &mut scratch.parent_map);
    scratch.rebuild_body_world_map();
    collect_interpolation_toggles_into(world, &mut scratch.interpolation_changes);
    let matrix = world.resource::<CollisionMatrix2D>().clone();
    {
        let worlds = world.resource_mut::<PhysicsWorlds2D>();
        scratch.migrate_or_drop_stale_handles(worlds);
        for (entity, rb, gt, collider, props, layers) in &scratch.routing {
            let w = worlds.get_or_default(rb.world);
            w.sync_entity(
                *entity,
                rb,
                gt.position,
                gt.rotation,
                collider.as_ref(),
                props.as_ref(),
                layers.as_ref(),
                Some(&matrix),
            );
        }

        // Compound colliders: attach child entities' Collider2D shapes to
        // their owning body's rapier body.
        for (entity, collider, props, layers, immediate_parent, lt) in &scratch.child_colliders {
            let Some((body_entity, body_world)) = resolve_owning_body(
                *immediate_parent,
                &scratch.parent_map,
                &scratch.body_world_map,
            ) else {
                tracing::warn!(
                    "Collider2D child entity {:?} has no Rigidbody2D ancestor — skipping",
                    entity
                );
                continue;
            };
            let w = worlds.get_or_default(body_world);
            let Some(body_handle) = w.lookup_body(body_entity) else {
                continue;
            };
            w.sync_child_collider(
                *entity,
                body_handle,
                collider,
                props.as_ref(),
                layers.as_ref(),
                lt.position,
                lt.rotation,
                Some(&matrix),
            );
        }
    }

    // Insert / refresh PrevGlobalTransform2D shadow components.
    insert_prev_global_transforms(world, &scratch.routing, &scratch.interpolation_changes);
    world.insert_resource(scratch);
}

fn collect_child_collider_snapshots_into(world: &World, out: &mut Vec<ChildColliderSnapshot2D>) {
    out.clear();
    let collider_tid = ComponentTypeId::of::<Collider2D>();
    let parent_tid = ComponentTypeId::of::<Parent>();
    let rb_tid = ComponentTypeId::of::<Rigidbody2D>();
    let disabled_tid = ComponentTypeId::of::<acacia_ecs::Disabled>();
    let disabled_by_parent_tid = ComponentTypeId::of::<acacia_ecs::DisabledByParent>();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(collider_tid)
            || !table.has_component(parent_tid)
            || table.has_component(rb_tid)
            || table.has_component(disabled_tid)
            || table.has_component(disabled_by_parent_tid)
        {
            continue;
        }
        for entity in table.entities() {
            let entity = *entity;
            let collider = match world.get_component::<Collider2D>(entity) {
                Some(c) => c.clone(),
                None => continue,
            };
            let parent = match world.get_component::<Parent>(entity) {
                Some(p) => p.0,
                None => continue,
            };
            let props = world.get_component::<ColliderProps2D>(entity).copied();
            let layers = world.get_component::<Layers2D>(entity).copied();
            let lt = world
                .get_component::<LocalTransform2D>(entity)
                .copied()
                .unwrap_or_else(LocalTransform2D::identity);
            out.push((entity, collider, props, layers, parent, lt));
        }
    }
}

fn collect_parent_map_into(world: &World, out: &mut HashMap<Entity, Entity>) {
    out.clear();
    let parent_tid = ComponentTypeId::of::<Parent>();
    let disabled_tid = ComponentTypeId::of::<acacia_ecs::Disabled>();
    let disabled_by_parent_tid = ComponentTypeId::of::<acacia_ecs::DisabledByParent>();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(parent_tid)
            || table.has_component(disabled_tid)
            || table.has_component(disabled_by_parent_tid)
        {
            continue;
        }
        for entity in table.entities() {
            if let Some(p) = world.get_component::<Parent>(*entity) {
                out.insert(*entity, p.0);
            }
        }
    }
}

fn collect_rigidbody_snapshots_into(world: &World, out: &mut Vec<Rigidbody2DSnapshot>) {
    out.clear();
    let rb_tid = ComponentTypeId::of::<Rigidbody2D>();
    let disabled_tid = ComponentTypeId::of::<acacia_ecs::Disabled>();
    let disabled_by_parent_tid = ComponentTypeId::of::<acacia_ecs::DisabledByParent>();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(rb_tid)
            || table.has_component(disabled_tid)
            || table.has_component(disabled_by_parent_tid)
        {
            continue;
        }
        for entity in table.entities() {
            let entity = *entity;
            let rb = match world.get_component::<Rigidbody2D>(entity) {
                Some(r) => *r,
                None => continue,
            };
            let gt = world
                .get_component::<GlobalTransform2D>(entity)
                .copied()
                .unwrap_or(GlobalTransform2D::identity());
            let collider = world.get_component::<Collider2D>(entity).cloned();
            let props = world.get_component::<ColliderProps2D>(entity).copied();
            let layers = world.get_component::<Layers2D>(entity).copied();
            out.push((entity, rb, gt, collider, props, layers));
        }
    }
}

/// Walk archetypes; for each Rigidbody2D entity whose `interpolation` was
/// toggled this frame OR which has no `PrevGlobalTransform2D` yet, mark for a
/// refresh from the current `GlobalTransform2D`.
fn collect_interpolation_toggles_into(
    world: &World,
    out: &mut Vec<(Entity, PrevGlobalTransform2D)>,
) {
    out.clear();
    let rb_tid = ComponentTypeId::of::<Rigidbody2D>();
    let prev_tid = ComponentTypeId::of::<PrevGlobalTransform2D>();
    let disabled_tid = ComponentTypeId::of::<acacia_ecs::Disabled>();
    let disabled_by_parent_tid = ComponentTypeId::of::<acacia_ecs::DisabledByParent>();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(rb_tid)
            || table.has_component(disabled_tid)
            || table.has_component(disabled_by_parent_tid)
        {
            continue;
        }
        for entity in table.entities() {
            let entity = *entity;
            let needs_init = !table.has_component(prev_tid);
            let rb = match world.get_component::<Rigidbody2D>(entity) {
                Some(r) => *r,
                None => continue,
            };
            let gt = world
                .get_component::<GlobalTransform2D>(entity)
                .copied()
                .unwrap_or(GlobalTransform2D::identity());
            if needs_init || rb.interpolation == Interpolation2D::Interpolate {
                out.push((
                    entity,
                    PrevGlobalTransform2D {
                        position: gt.position,
                        rotation: gt.rotation,
                        scale: gt.scale,
                    },
                ));
            }
        }
    }
}

fn insert_prev_global_transforms(
    world: &mut World,
    snapshots: &[Rigidbody2DSnapshot],
    interpolation_init: &[(Entity, PrevGlobalTransform2D)],
) {
    // Init: insert PrevGlobalTransform2D where it was missing OR toggled.
    for (entity, prev) in interpolation_init {
        world.add_component(*entity, *prev);
    }
    // Ensure every Rigidbody2D entity has a PrevGlobalTransform2D shadow
    // regardless of interpolation mode (cheap, simplifies writeback).
    for (entity, _rb, gt, _c, _p, _l) in snapshots {
        if world
            .get_component::<PrevGlobalTransform2D>(*entity)
            .is_none()
        {
            world.add_component(
                *entity,
                PrevGlobalTransform2D {
                    position: gt.position,
                    rotation: gt.rotation,
                    scale: gt.scale,
                },
            );
        }
    }
}

/// For each entity in `routing`, if any world OTHER than `rb.world` is still
/// holding a rapier handle for that entity, drop it. Bounded work because we
/// iterate over rapier handle counts, not entity counts.
fn populate_body_world_map_from_routing(
    routing: &[Rigidbody2DSnapshot],
    out: &mut HashMap<Entity, World2DId>,
) {
    out.clear();
    out.extend(routing.iter().map(|(e, rb, _, _, _, _)| (*e, rb.world)));
}

fn migrate_or_drop_stale_handles(
    worlds: &mut PhysicsWorlds2D,
    want: &HashMap<Entity, World2DId>,
    to_remove: &mut Vec<(World2DId, Entity)>,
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

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;

    #[test]
    fn sync_scratch_collectors_reuse_capacity() {
        let mut world = World::new();
        world.register_component::<Rigidbody2D>("Rigidbody2D");
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        world.register_component::<Collider2D>("Collider2D");
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        world.register_component::<Parent>("Parent");
        world.register_component::<acacia_ecs::hierarchy::Children>("Children");
        let body = world.spawn();
        world.add_component(body, Rigidbody2D::default());
        world.add_component(body, GlobalTransform2D::identity());

        let child = world.spawn();
        world.add_component(child, Collider2D::circle(0.5));
        world.add_component(child, LocalTransform2D::identity());
        world.set_parent(child, body);

        let mut scratch = PhysicsSyncScratch2D::default();
        scratch.routing.reserve(4);
        scratch.child_colliders.reserve(4);
        scratch.parent_map.reserve(4);
        scratch.body_world_map.reserve(4);
        scratch.interpolation_changes.reserve(4);
        let capacities = (
            scratch.routing.capacity(),
            scratch.child_colliders.capacity(),
            scratch.parent_map.capacity(),
            scratch.body_world_map.capacity(),
            scratch.interpolation_changes.capacity(),
        );

        collect_rigidbody_snapshots_into(&world, &mut scratch.routing);
        collect_child_collider_snapshots_into(&world, &mut scratch.child_colliders);
        collect_parent_map_into(&world, &mut scratch.parent_map);
        scratch.rebuild_body_world_map();
        collect_interpolation_toggles_into(&world, &mut scratch.interpolation_changes);

        assert_eq!(scratch.routing.len(), 1);
        assert_eq!(scratch.child_colliders.len(), 1);
        assert_eq!(scratch.parent_map.get(&child), Some(&body));
        assert_eq!(scratch.body_world_map.get(&body), Some(&World2DId(0)));
        assert_eq!(scratch.interpolation_changes.len(), 1);
        assert_eq!(scratch.routing.capacity(), capacities.0);
        assert_eq!(scratch.child_colliders.capacity(), capacities.1);
        assert_eq!(scratch.parent_map.capacity(), capacities.2);
        assert_eq!(scratch.body_world_map.capacity(), capacities.3);
        assert_eq!(scratch.interpolation_changes.capacity(), capacities.4);

        world
            .get_component_mut::<GlobalTransform2D>(body)
            .unwrap()
            .position = Vec2::new(2.0, 3.0);
        collect_rigidbody_snapshots_into(&world, &mut scratch.routing);
        collect_child_collider_snapshots_into(&world, &mut scratch.child_colliders);
        collect_parent_map_into(&world, &mut scratch.parent_map);
        scratch.rebuild_body_world_map();
        collect_interpolation_toggles_into(&world, &mut scratch.interpolation_changes);

        assert_eq!(scratch.routing.capacity(), capacities.0);
        assert_eq!(scratch.child_colliders.capacity(), capacities.1);
        assert_eq!(scratch.parent_map.capacity(), capacities.2);
        assert_eq!(scratch.body_world_map.capacity(), capacities.3);
        assert_eq!(scratch.interpolation_changes.capacity(), capacities.4);
    }
}

/// Used by the scheduled step system and the exclusive simulate helper to
/// route force-buffer entries to the right world via the entity's
/// `Rigidbody2D.world`.
pub(crate) fn collect_world_ids(world: &World) -> HashMap<Entity, World2DId> {
    let rb_tid = ComponentTypeId::of::<Rigidbody2D>();
    let mut out = HashMap::new();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(rb_tid) {
            continue;
        }
        for entity in table.entities() {
            if let Some(rb) = world.get_component::<Rigidbody2D>(*entity) {
                out.insert(*entity, rb.world);
            }
        }
    }
    out
}
