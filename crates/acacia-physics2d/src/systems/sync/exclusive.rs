use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::{GlobalTransform2D, IncludeInactive, LocalTransform2D, World};
use hashbrown::HashMap;

use crate::components::{
    BodyType2D, Collider2D, ColliderProps2D, Interpolation2D, PrevGlobalTransform2D, Rigidbody2D,
    WorldId2D,
};
use crate::layers::{CollisionMatrix2D, Layers2D};
use crate::resources::PhysicsWorlds2D;

use super::{
    remove_entity_from_other_worlds, resolve_owning_body, ChildColliderSnapshot2D,
    PhysicsSyncScratch2D, RigidbodySnapshot2D,
};

pub fn sync_2d_exclusive(world: &mut World) {
    // Pull the authored matrix from the settings bridge before reading the
    // runtime matrix below, so the manual Script-mode path filters with the
    // same layers as the scheduled FixedUpdate path.
    super::apply_collision_matrix_2d_exclusive(world);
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

pub(crate) fn collect_child_collider_snapshots_into(
    world: &World,
    out: &mut Vec<ChildColliderSnapshot2D>,
) {
    out.clear();
    let collider_tid = ComponentTypeId::of::<Collider2D>();
    let rb_tid = ComponentTypeId::of::<Rigidbody2D>();
    let disabled_tid = ComponentTypeId::of::<acacia_ecs::Disabled>();
    for table in world.archetypes().tables(IncludeInactive) {
        if !table.has_component(collider_tid)
            || table.has_component(rb_tid)
            || table.has_component(disabled_tid)
        {
            continue;
        }
        for (_, entity) in table.rows(IncludeInactive) {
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

pub(crate) fn collect_parent_map_into(world: &World, out: &mut HashMap<Entity, Entity>) {
    out.clear();
    let parent_tid = ComponentTypeId::of::<Parent>();
    let disabled_tid = ComponentTypeId::of::<acacia_ecs::Disabled>();
    for table in world.archetypes().tables(IncludeInactive) {
        if !table.has_component(parent_tid) || table.has_component(disabled_tid) {
            continue;
        }
        for (_, entity) in table.rows(IncludeInactive) {
            if !world.is_active_in_hierarchy(entity) {
                continue;
            }
            if let Some(p) = world.get_component::<Parent>(entity) {
                out.insert(entity, p.0);
            }
        }
    }
}

pub(crate) fn collect_rigidbody_snapshots_into(world: &World, out: &mut Vec<RigidbodySnapshot2D>) {
    out.clear();
    let rb_tid = ComponentTypeId::of::<Rigidbody2D>();
    let disabled_tid = ComponentTypeId::of::<acacia_ecs::Disabled>();
    for table in world.archetypes().tables(IncludeInactive) {
        if !table.has_component(rb_tid) || table.has_component(disabled_tid) {
            continue;
        }
        for (_, entity) in table.rows(IncludeInactive) {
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
                .unwrap_or_else(GlobalTransform2D::identity);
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
pub(crate) fn collect_interpolation_toggles_into(
    world: &World,
    out: &mut Vec<(Entity, PrevGlobalTransform2D)>,
) {
    out.clear();
    let rb_tid = ComponentTypeId::of::<Rigidbody2D>();
    let prev_tid = ComponentTypeId::of::<PrevGlobalTransform2D>();
    let disabled_tid = ComponentTypeId::of::<acacia_ecs::Disabled>();
    for table in world.archetypes().tables(IncludeInactive) {
        if !table.has_component(rb_tid) || table.has_component(disabled_tid) {
            continue;
        }
        for (_, entity) in table.rows(IncludeInactive) {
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
                .unwrap_or_else(GlobalTransform2D::identity);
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

/// Used by the scheduled step system and the exclusive simulate helper to
/// route force-buffer entries to the right world via the entity's
/// `Rigidbody2D.world`.
pub(crate) fn collect_world_ids(world: &World) -> HashMap<Entity, WorldId2D> {
    let rb_tid = ComponentTypeId::of::<Rigidbody2D>();
    let mut out = HashMap::new();
    for table in world.archetypes().tables(IncludeInactive) {
        if !table.has_component(rb_tid) {
            continue;
        }
        for (_, entity) in table.rows(IncludeInactive) {
            if let Some(rb) = world.get_component::<Rigidbody2D>(entity) {
                out.insert(entity, rb.world);
            }
        }
    }
    out
}
