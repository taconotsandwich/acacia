use acacia_core::{BodyType, Entity};
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::query::filter::Without;
use acacia_ecs::{Active, Transform2D, World, WorldTransform2D};
use hashbrown::HashMap;

use crate::components::{Collider2D, ColliderProps2D, Interpolation, PrevWorldTransform2D, Rigidbody2D, WorldId2D};
use crate::resources::PhysicsWorlds2D;

use super::{
    ChildColliderSnapshot2D, PhysicsSyncScratch2D, RigidbodySnapshot2D, remove_entity_from_other_worlds,
    resolve_owning_body,
};

pub fn sync_2d_exclusive(world: &mut World) {
    let mut scratch = world.remove_resource::<PhysicsSyncScratch2D>().unwrap_or_default();
    collect_rigidbody_snapshots_into(world, &mut scratch.routing);
    collect_child_collider_snapshots_into(world, &mut scratch.child_colliders);
    collect_parent_map_into(world, &mut scratch.parent_map);
    scratch.rebuild_body_world_map();
    collect_interpolation_toggles_into(world, &mut scratch.interpolation_changes);
    {
        let worlds = world.resource_mut::<PhysicsWorlds2D>();
        scratch.migrate_or_drop_stale_handles(worlds);
        for (entity, rb, gt, collider, props) in &scratch.routing {
            let w = worlds.get_or_default(WorldId2D(rb.world_id()));
            w.sync_entity(
                *entity,
                rb,
                gt.position(),
                gt.rotation(),
                collider.as_ref(),
                props.as_ref(),
            );
        }

        let static_rigidbody = Rigidbody2D::default().with_body_type(BodyType::Static);
        for (entity, collider, props, immediate_parent, lt, gt) in &scratch.child_colliders {
            let owning_body = immediate_parent
                .and_then(|parent| resolve_owning_body(parent, &scratch.parent_map, &scratch.body_world_map));
            if let Some((body_entity, body_world)) = owning_body {
                if !worlds.get(body_world).is_some_and(|world| world.has_body(body_entity)) {
                    continue;
                }
                remove_entity_from_other_worlds(worlds, body_world, *entity, &mut scratch.stale_migrations);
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
                    lt.local_position(),
                    lt.local_rotation(),
                );
            } else {
                remove_entity_from_other_worlds(worlds, WorldId2D(0), *entity, &mut scratch.stale_migrations);
                worlds.get_or_default(WorldId2D(0)).sync_entity(
                    *entity,
                    &static_rigidbody,
                    gt.position(),
                    gt.rotation(),
                    Some(collider),
                    props.as_ref(),
                );
            }
        }
    }

    // Insert / refresh PrevWorldTransform2D shadow components.
    insert_prev_global_transforms(world, &scratch.routing, &scratch.interpolation_changes);
    world.insert_resource(scratch);
}

pub(crate) fn collect_child_collider_snapshots_into(world: &World, out: &mut Vec<ChildColliderSnapshot2D>) {
    out.clear();
    world.query_each::<(
        Entity,
        &Collider2D,
        Option<&ColliderProps2D>,
        Option<&Parent>,
        Option<&Transform2D>,
        Option<&WorldTransform2D>,
    ), Active, Without<Rigidbody2D>>(|(entity, collider, props, parent, lt, gt)| {
        out.push((
            entity,
            collider.clone(),
            props.copied(),
            parent.map(|parent| parent.0),
            lt.copied().unwrap_or_else(Transform2D::identity),
            gt.copied().unwrap_or_else(WorldTransform2D::identity),
        ));
    });
}

pub(crate) fn collect_parent_map_into(world: &World, out: &mut HashMap<Entity, Entity>) {
    out.clear();
    world.query_each::<(Entity, &Parent), Active, ()>(|(entity, parent)| {
        out.insert(entity, parent.0);
    });
}

pub(crate) fn collect_rigidbody_snapshots_into(world: &World, out: &mut Vec<RigidbodySnapshot2D>) {
    out.clear();
    world.query_each::<(
        Entity,
        &Rigidbody2D,
        Option<&WorldTransform2D>,
        Option<&Collider2D>,
        Option<&ColliderProps2D>,
    ), Active, ()>(|(entity, rb, gt, collider, props)| {
        out.push((
            entity,
            *rb,
            gt.copied().unwrap_or_else(WorldTransform2D::identity),
            collider.cloned(),
            props.copied(),
        ));
    });
}

/// For each active Rigidbody2D entity whose `interpolation` was toggled this
/// frame OR which has no `PrevWorldTransform2D` yet, mark for a refresh from
/// the current `WorldTransform2D`.
pub(crate) fn collect_interpolation_toggles_into(world: &World, out: &mut Vec<(Entity, PrevWorldTransform2D)>) {
    out.clear();
    world.query_each::<(
        Entity,
        &Rigidbody2D,
        Option<&WorldTransform2D>,
        Option<&PrevWorldTransform2D>,
    ), Active, ()>(|(entity, rb, gt, prev)| {
        let gt = gt.copied().unwrap_or_else(WorldTransform2D::identity);
        if prev.is_none() || rb.interpolation() == Interpolation::Interpolate {
            out.push((
                entity,
                PrevWorldTransform2D {
                    position: gt.position(),
                    rotation: gt.rotation(),
                    scale: gt.scale(),
                },
            ));
        }
    });
}

fn insert_prev_global_transforms(
    world: &mut World,
    snapshots: &[RigidbodySnapshot2D],
    interpolation_init: &[(Entity, PrevWorldTransform2D)],
) {
    // Init: insert PrevWorldTransform2D where it was missing OR toggled.
    for (entity, prev) in interpolation_init {
        world.add_component(*entity, *prev);
    }
    // Ensure every Rigidbody2D entity has a PrevWorldTransform2D shadow
    // regardless of interpolation mode (cheap, simplifies writeback).
    for (entity, _rb, gt, _c, _p) in snapshots {
        if world.get_component::<PrevWorldTransform2D>(*entity).is_none() {
            world.add_component(
                *entity,
                PrevWorldTransform2D {
                    position: gt.position(),
                    rotation: gt.rotation(),
                    scale: gt.scale(),
                },
            );
        }
    }
}

/// Used by the exclusive simulate helper to route force-buffer entries to
/// the world of each active `Rigidbody2D`, as the scheduled step does. A
/// disabled body gets no route, so its forces are dropped.
pub(crate) fn collect_world_ids(world: &World) -> HashMap<Entity, WorldId2D> {
    let mut out = HashMap::new();
    world.query_each::<(Entity, &Rigidbody2D), Active, ()>(|(entity, rb)| {
        out.insert(entity, WorldId2D(rb.world_id()));
    });
    out
}
