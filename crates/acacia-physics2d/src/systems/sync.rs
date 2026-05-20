//! Sync ECS data → rapier2d. Per-world routing via `Rigidbody2D.world`.

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::query::filter::Changed;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{GlobalTransform2D, World};
use hashbrown::HashMap;

use crate::components::{
    Collider2D, ColliderProps2D, Interpolation2D, PrevGlobalTransform2D, Rigidbody2D, World2DId,
};
use crate::layers::{CollisionMatrix2D, Layers2D};
use crate::resources::PhysicsWorlds2D;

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
    Changed<Collider2D>,
>;

pub fn physics_sync_2d(
    bodies: SyncQuery<'_>,
    changed_colliders: ChangedColliderQuery<'_>,
    mut worlds: ResMut<PhysicsWorlds2D>,
    matrix: Res<CollisionMatrix2D>,
) {
    // Build routing snapshot first so we can mutate worlds without holding the
    // query borrow across iteration. Per plan "Borrow constraint" note.
    let routing: Vec<Rigidbody2DSnapshot> = bodies
        .iter()
        .map(|(e, rb, gt, c, p, l)| (e, *rb, *gt, c.cloned(), p.copied(), l.copied()))
        .collect();

    // Migration: drop rapier handles whose entity now lives in a different world.
    migrate_or_drop_stale_handles(&mut worlds, &routing);

    let matrix_ref: &CollisionMatrix2D = &matrix;
    for (entity, rb, gt, collider, props, layers) in &routing {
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
}

/// `&mut World` variant used by `App::physics2d_simulate`.
pub fn sync_2d_exclusive(world: &mut World) {
    let snapshots = collect_rigidbody_snapshots(world);
    let interpolation_changes = collect_interpolation_toggles(world);
    let matrix = world.resource::<CollisionMatrix2D>().clone();
    {
        let worlds = world.resource_mut::<PhysicsWorlds2D>();
        migrate_or_drop_stale_handles(worlds, &snapshots);
        for (entity, rb, gt, collider, props, layers) in &snapshots {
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
    }

    // Insert / refresh PrevGlobalTransform2D shadow components.
    insert_prev_global_transforms(world, &snapshots, &interpolation_changes);
}

/// Collect a snapshot of every entity carrying a `Rigidbody2D`, including its
/// current `GlobalTransform2D` and (optional) collider components. Used by
/// the exclusive path and by `physics_step_2d` for force routing.
pub(crate) fn collect_rigidbody_snapshots(world: &World) -> Vec<Rigidbody2DSnapshot> {
    let rb_tid = ComponentTypeId::of::<Rigidbody2D>();
    let mut out = Vec::new();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(rb_tid) {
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
    out
}

/// Walk archetypes; for each Rigidbody2D entity whose `interpolation` was
/// toggled this frame OR which has no `PrevGlobalTransform2D` yet, mark for a
/// refresh from the current `GlobalTransform2D`.
fn collect_interpolation_toggles(world: &World) -> Vec<(Entity, PrevGlobalTransform2D)> {
    let rb_tid = ComponentTypeId::of::<Rigidbody2D>();
    let prev_tid = ComponentTypeId::of::<PrevGlobalTransform2D>();
    let mut out = Vec::new();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(rb_tid) {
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
    out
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
fn migrate_or_drop_stale_handles(worlds: &mut PhysicsWorlds2D, routing: &[Rigidbody2DSnapshot]) {
    let want: HashMap<Entity, World2DId> = routing
        .iter()
        .map(|(e, rb, _, _, _, _)| (*e, rb.world))
        .collect();
    let mut to_remove: Vec<(World2DId, Entity)> = Vec::new();
    for (wid, w) in worlds.iter() {
        for e in w.tracked_entities() {
            if let Some(target) = want.get(&e) {
                if target != wid {
                    to_remove.push((*wid, e));
                }
            }
        }
    }
    for (wid, e) in to_remove {
        if let Some(w) = worlds.get_mut(wid) {
            w.remove_body(e);
        }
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
