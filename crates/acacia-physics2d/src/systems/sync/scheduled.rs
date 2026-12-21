use acacia_core::BodyType;
use acacia_ecs::system::param::{Res, ResMut};
use acacia_physics_core::inspection::{PhysicsDimension, PhysicsInspectionState, PhysicsPhase, PhysicsPhaseGuard};

use crate::resources::PhysicsWorlds2D;

use super::{
    PhysicsSyncQueries, PhysicsSyncScratch2D, Rigidbody2D, WorldId2D, remove_entity_from_other_worlds,
    resolve_owning_body,
};

pub fn physics_sync_2d(
    queries: PhysicsSyncQueries<'_>,
    mut worlds: ResMut<PhysicsWorlds2D>,

    mut scratch: ResMut<PhysicsSyncScratch2D>,
    inspection: Option<Res<PhysicsInspectionState>>,
) {
    let _phase = PhysicsPhaseGuard::begin(inspection.as_deref(), PhysicsDimension::Dim2, PhysicsPhase::Sync);
    let (bodies, changed_colliders, children, parents, rigidbodies) = queries;
    let scratch = &mut *scratch;
    // Build routing snapshot first so we can mutate worlds without holding the
    // query borrow across iteration. Per plan "Borrow constraint" note.
    scratch.routing.clear();
    scratch.routing.extend(
        bodies
            .iter()
            .map(|(e, rb, gt, c, p)| (e, *rb, *gt, c.cloned(), p.copied())),
    );
    scratch.rebuild_body_world_map();

    // Migration: drop rapier handles whose entity now lives in a different world.
    scratch.migrate_or_drop_stale_handles(&mut worlds);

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

    // Rebuild backend colliders whose ECS `Collider2D` changed shape.
    for (entity, collider, props) in changed_colliders.iter() {
        for (_, w) in worlds.iter_mut() {
            if w.has_collider(entity) {
                w.rebuild_collider(entity, collider, props);
            }
        }
    }

    // Attach bare colliders to their nearest owning body, or create a fixed
    // body in the default world when the hierarchy has no Rigidbody2D.
    scratch.child_colliders.clear();
    scratch
        .child_colliders
        .extend(children.iter().map(|(e, c, p, gt, parent, lt)| {
            (
                e,
                c.clone(),
                p.copied(),
                parent.map(|parent| parent.0),
                lt.copied().unwrap_or_else(acacia_ecs::Transform2D::identity),
                gt.copied().unwrap_or_else(acacia_ecs::WorldTransform2D::identity),
            )
        }));

    // Build hashmaps for parent / rigidbody lookups so the chain walk is O(1)
    // per hop rather than a linear scan over the queries.
    scratch.parent_map.clear();
    scratch.parent_map.extend(parents.iter().map(|(e, p)| (e, p.0)));
    scratch.body_world_map.clear();
    scratch
        .body_world_map
        .extend(rigidbodies.iter().map(|(e, rb)| (e, WorldId2D(rb.world_id()))));

    let static_rigidbody = Rigidbody2D::default().with_body_type(BodyType::Static);
    for (entity, collider, props, immediate_parent, lt, gt) in &scratch.child_colliders {
        let owning_body = immediate_parent
            .and_then(|parent| resolve_owning_body(parent, &scratch.parent_map, &scratch.body_world_map));
        if let Some((body_entity, body_world)) = owning_body {
            if !worlds.get(body_world).is_some_and(|world| world.has_body(body_entity)) {
                continue;
            }
            remove_entity_from_other_worlds(&mut worlds, body_world, *entity, &mut scratch.stale_migrations);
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
            remove_entity_from_other_worlds(&mut worlds, WorldId2D(0), *entity, &mut scratch.stale_migrations);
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
