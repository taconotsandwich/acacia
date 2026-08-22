use acacia_ecs::system::param::{Res, ResMut};
use acacia_ecs::tags::CollisionMatrices;
use acacia_ecs::World;

use crate::components::BodyType2D;
use crate::layers::CollisionMatrix2D;
use crate::resources::PhysicsWorlds2D;

use super::{
    remove_entity_from_other_worlds, resolve_owning_body, PhysicsSyncQueries, PhysicsSyncScratch2D,
    Rigidbody2D, WorldId2D,
};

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
                lt.copied()
                    .unwrap_or_else(acacia_ecs::LocalTransform2D::identity),
                gt.copied()
                    .unwrap_or_else(acacia_ecs::GlobalTransform2D::identity),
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
