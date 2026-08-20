//! Sync ECS data → physics backend. Per-world routing via `Rigidbody2D.world`.

use acacia_core::{ComponentTypeId, Entity, Resource};
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::query::filter::{Changed, Without};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::tags::CollisionMatrices;
use acacia_ecs::{Active, GlobalTransform2D, LocalTransform2D, World};
use hashbrown::HashMap;

use crate::components::{
    BodyType2D, Collider2D, ColliderProps2D, Interpolation2D, PrevGlobalTransform2D, Rigidbody2D,
    WorldId2D,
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
    let target = {
        let Some(bridge) = world.get_resource::<CollisionMatrices>() else {
            return;
        };
        bridge.matrix_2d
    };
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
    (Changed<Collider2D>, Active),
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
    (Without<Rigidbody2D>, Active),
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

pub fn physics_sync_2d(
    queries: PhysicsSyncQueries<'_>,
    mut worlds: ResMut<PhysicsWorlds2D>,
    matrix: Res<CollisionMatrix2D>,
    mut scratch: ResMut<PhysicsSyncScratch2D>,
) {
    let (bodies, changed_colliders, children, parents, rigidbodies) = queries;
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

    // Rebuild backend colliders whose ECS `Collider2D` changed shape.
    for (entity, rb, collider, props, layers) in changed_colliders.iter() {
        let w = worlds.get_or_default(rb.world);
        if w.has_collider(entity) {
            w.rebuild_collider(entity, collider, props, layers, Some(matrix_ref));
        }
    }

    // Attach bare colliders to their nearest owning body, or create a fixed
    // body in the default world when the hierarchy has no Rigidbody2D.
    scratch.child_colliders.clear();
    scratch
        .child_colliders
        .extend(children.iter().map(|(e, c, p, l, gt, parent, lt)| {
            (
                e,
                c.clone(),
                p.copied(),
                l.copied(),
                parent.map(|parent| parent.0),
                lt.copied().unwrap_or_else(LocalTransform2D::identity),
                gt.copied().unwrap_or_else(GlobalTransform2D::identity),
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

    let static_rigidbody = Rigidbody2D {
        body_type: BodyType2D::Static,
        ..Rigidbody2D::default()
    };
    for (entity, collider, props, layers, immediate_parent, lt, gt) in &scratch.child_colliders {
        let owning_body = immediate_parent.and_then(|parent| {
            resolve_owning_body(parent, &scratch.parent_map, &scratch.body_world_map)
        });
        if let Some((body_entity, body_world)) = owning_body {
            if !worlds
                .get(body_world)
                .is_some_and(|world| world.has_body(body_entity))
            {
                continue;
            }
            remove_entity_from_other_worlds(
                &mut worlds,
                body_world,
                *entity,
                &mut scratch.stale_migrations,
            );
            let w = worlds.get_or_default(body_world);
            if !w.has_body(body_entity) {
                continue;
            }
            if w.has_body(*entity) {
                w.remove_body(*entity);
            }
            w.sync_child_collider(
                *entity,
                body_entity,
                collider,
                props.as_ref(),
                layers.as_ref(),
                lt.position,
                lt.rotation,
                Some(matrix_ref),
            );
        } else {
            remove_entity_from_other_worlds(
                &mut worlds,
                WorldId2D(0),
                *entity,
                &mut scratch.stale_migrations,
            );
            worlds.get_or_default(WorldId2D(0)).sync_entity(
                *entity,
                &static_rigidbody,
                gt.position,
                gt.rotation,
                Some(collider),
                props.as_ref(),
                layers.as_ref(),
                Some(matrix_ref),
            );
        }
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

        let static_rigidbody = Rigidbody2D {
            body_type: BodyType2D::Static,
            ..Rigidbody2D::default()
        };
        for (entity, collider, props, layers, immediate_parent, lt, gt) in &scratch.child_colliders
        {
            let owning_body = immediate_parent.and_then(|parent| {
                resolve_owning_body(parent, &scratch.parent_map, &scratch.body_world_map)
            });
            if let Some((body_entity, body_world)) = owning_body {
                if !worlds
                    .get(body_world)
                    .is_some_and(|world| world.has_body(body_entity))
                {
                    continue;
                }
                remove_entity_from_other_worlds(
                    worlds,
                    body_world,
                    *entity,
                    &mut scratch.stale_migrations,
                );
                let w = worlds.get_or_default(body_world);
                if !w.has_body(body_entity) {
                    continue;
                }
                if w.has_body(*entity) {
                    w.remove_body(*entity);
                }
                w.sync_child_collider(
                    *entity,
                    body_entity,
                    collider,
                    props.as_ref(),
                    layers.as_ref(),
                    lt.position,
                    lt.rotation,
                    Some(&matrix),
                );
            } else {
                remove_entity_from_other_worlds(
                    worlds,
                    WorldId2D(0),
                    *entity,
                    &mut scratch.stale_migrations,
                );
                worlds.get_or_default(WorldId2D(0)).sync_entity(
                    *entity,
                    &static_rigidbody,
                    gt.position,
                    gt.rotation,
                    Some(collider),
                    props.as_ref(),
                    layers.as_ref(),
                    Some(&matrix),
                );
            }
        }
    }

    // Insert / refresh PrevGlobalTransform2D shadow components.
    insert_prev_global_transforms(world, &scratch.routing, &scratch.interpolation_changes);
    world.insert_resource(scratch);
}

fn collect_child_collider_snapshots_into(world: &World, out: &mut Vec<ChildColliderSnapshot2D>) {
    out.clear();
    let collider_tid = ComponentTypeId::of::<Collider2D>();
    let rb_tid = ComponentTypeId::of::<Rigidbody2D>();
    let disabled_tid = ComponentTypeId::of::<acacia_ecs::Disabled>();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(collider_tid)
            || table.has_component(rb_tid)
            || table.has_component(disabled_tid)
        {
            continue;
        }
        for entity in table.entities() {
            let entity = *entity;
            if !world.is_active_in_hierarchy(entity) {
                continue;
            }
            let collider = match world.get_component::<Collider2D>(entity) {
                Some(c) => c.clone(),
                None => continue,
            };
            let parent = world.get_component::<Parent>(entity).map(|parent| parent.0);
            let props = world
                .get_component::<ColliderProps2D>(entity)
                .map(|props| *props);
            let layers = world
                .get_component::<Layers2D>(entity)
                .map(|layers| *layers);
            let lt = world
                .get_component::<LocalTransform2D>(entity)
                .map(|transform| *transform)
                .unwrap_or_else(LocalTransform2D::identity);
            let gt = world
                .get_component::<GlobalTransform2D>(entity)
                .map(|transform| *transform)
                .unwrap_or_else(GlobalTransform2D::identity);
            out.push((entity, collider, props, layers, parent, lt, gt));
        }
    }
}

fn collect_parent_map_into(world: &World, out: &mut HashMap<Entity, Entity>) {
    out.clear();
    let parent_tid = ComponentTypeId::of::<Parent>();
    let disabled_tid = ComponentTypeId::of::<acacia_ecs::Disabled>();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(parent_tid) || table.has_component(disabled_tid) {
            continue;
        }
        for entity in table.entities() {
            if !world.is_active_in_hierarchy(*entity) {
                continue;
            }
            if let Some(p) = world.get_component::<Parent>(*entity) {
                out.insert(*entity, p.0);
            }
        }
    }
}

fn collect_rigidbody_snapshots_into(world: &World, out: &mut Vec<RigidbodySnapshot2D>) {
    out.clear();
    let rb_tid = ComponentTypeId::of::<Rigidbody2D>();
    let disabled_tid = ComponentTypeId::of::<acacia_ecs::Disabled>();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(rb_tid) || table.has_component(disabled_tid) {
            continue;
        }
        for entity in table.entities() {
            let entity = *entity;
            if !world.is_active_in_hierarchy(entity) {
                continue;
            }
            let rb = match world.get_component::<Rigidbody2D>(entity) {
                Some(r) => *r,
                None => continue,
            };
            let gt = world
                .get_component::<GlobalTransform2D>(entity)
                .map(|transform| *transform)
                .unwrap_or(GlobalTransform2D::identity());
            let collider = world
                .get_component::<Collider2D>(entity)
                .map(|collider| collider.clone());
            let props = world
                .get_component::<ColliderProps2D>(entity)
                .map(|props| *props);
            let layers = world
                .get_component::<Layers2D>(entity)
                .map(|layers| *layers);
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
    for table in world.archetypes().tables_iter() {
        if !table.has_component(rb_tid) || table.has_component(disabled_tid) {
            continue;
        }
        for entity in table.entities() {
            let entity = *entity;
            if !world.is_active_in_hierarchy(entity) {
                continue;
            }
            let needs_init = !table.has_component(prev_tid);
            let rb = match world.get_component::<Rigidbody2D>(entity) {
                Some(r) => *r,
                None => continue,
            };
            let gt = world
                .get_component::<GlobalTransform2D>(entity)
                .map(|transform| *transform)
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
    snapshots: &[RigidbodySnapshot2D],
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

/// Used by the scheduled step system and the exclusive simulate helper to
/// route force-buffer entries to the right world via the entity's
/// `Rigidbody2D.world`.
pub(crate) fn collect_world_ids(world: &World) -> HashMap<Entity, WorldId2D> {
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

#[cfg(test)]
#[path = "../tests/systems/sync/mod.rs"]
mod tests;
