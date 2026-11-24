use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::query::filter::{Added, Changed, With, Without};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, GlobalTransform3D};

use crate::components::Collider3D as EcsCollider;
use crate::components::{BodyType3D, ColliderProps3D, Rigidbody3D};
use crate::resources::{PhysicsConfig3D, PhysicsWorld3D};

type SyncQuery<'w> = Query<
    'w,
    (
        Entity,
        &'static Rigidbody3D,
        &'static GlobalTransform3D,
        Option<&'static EcsCollider>,
        Option<&'static ColliderProps3D>,
    ),
    Active,
>;

type ChildColliderQuery<'w> = Query<
    'w,
    (
        Entity,
        Option<&'static EcsCollider>,
        Option<&'static ColliderProps3D>,
        Option<&'static GlobalTransform3D>,
        Option<&'static Parent>,
    ),
    Active,
    Without<Rigidbody3D>,
>;

const MAX_PARENT_CHAIN_DEPTH: usize = 32;

/// Query for body colliders that were added or re-enabled since last sync.
/// A body only builds its own collider when the body is created, so a
/// collider disabled and enabled again on a live body is put back here.
type AddedBodyColliderQuery<'w> = Query<
    'w,
    (
        Entity,
        &'static EcsCollider,
        Option<&'static ColliderProps3D>,
    ),
    Active,
    (Added<EcsCollider>, With<Rigidbody3D>),
>;

/// Query for entities whose `Collider3D` component has been mutated since last
/// sync. This lets us detect runtime shape changes and rebuild the Rapier
/// collider accordingly.
type ChangedColliderQuery<'w> = Query<
    'w,
    (
        Entity,
        &'static EcsCollider,
        Option<&'static ColliderProps3D>,
    ),
    Active,
    Changed<EcsCollider>,
>;

/// Query for entities whose `ColliderProps3D` has been mutated since last sync.
/// This catches density, material, and trigger flag changes that affect mass
/// properties and collision behavior without changing the collider shape.
type ChangedPropsQuery<'w> = Query<
    'w,
    (
        Entity,
        Option<&'static EcsCollider>,
        &'static ColliderProps3D,
    ),
    Active,
    Changed<ColliderProps3D>,
>;

pub fn physics_sync(
    query: SyncQuery<'_>,
    child_collider_query: ChildColliderQuery<'_>,
    changed_collider_query: ChangedColliderQuery<'_>,
    changed_props_query: ChangedPropsQuery<'_>,
    added_body_collider_query: AddedBodyColliderQuery<'_>,
    mut physics_world: ResMut<PhysicsWorld3D>,
    config: Res<PhysicsConfig3D>,
) {
    let parent_map: HashMap<_, _> = child_collider_query
        .iter()
        .filter_map(|(entity, _collider, _props, _transform, parent)| {
            parent.map(|parent| (entity, parent.0))
        })
        .collect();
    // Only a parented child collider looks for its owning body, so a scene
    // without one skips mapping every body.
    let body_transforms: HashMap<_, _> = if parent_map.is_empty() {
        HashMap::new()
    } else {
        query
            .iter()
            .map(|(entity, _rb, transform, _collider, _props)| (entity, *transform))
            .collect()
    };

    // -----------------------------------------------------------------------
    // Detect runtime collider shape changes and rebuild the Rapier collider.
    // -----------------------------------------------------------------------
    // Track entities whose colliders were just rebuilt so we don't re-process
    // them in the main sync loop below.
    let mut rebuilt_collider_entities = std::collections::HashSet::new();

    for (entity, collider_shape, collider_props) in added_body_collider_query.iter() {
        if physics_world.has_body(entity) && !physics_world.has_collider(entity) {
            physics_world.sync_child_collider(entity, entity, collider_shape, collider_props, None);
            rebuilt_collider_entities.insert(entity);
        }
    }

    for (entity, collider_shape, collider_props) in changed_collider_query.iter() {
        if physics_world.rebuild_collider(entity, collider_shape, collider_props, true) {
            rebuilt_collider_entities.insert(entity);
        }
    }

    // -----------------------------------------------------------------------
    // Detect runtime ColliderProps3D changes (density, trigger, material) and
    // rebuild the Rapier collider to update mass properties.
    // -----------------------------------------------------------------------
    for (entity, collider_shape, collider_props) in changed_props_query.iter() {
        if rebuilt_collider_entities.contains(&entity) {
            continue;
        }
        let Some(collider_shape) = collider_shape else {
            continue;
        };
        if physics_world.rebuild_collider(entity, collider_shape, Some(collider_props), false) {
            rebuilt_collider_entities.insert(entity);
        }
    }

    for (entity, rb, transform, collider, collider_props) in query.iter() {
        // Skip collider creation if this entity's collider was already rebuilt
        // by the changed-collider loop above.
        let collider = if rebuilt_collider_entities.contains(&entity) {
            None
        } else {
            collider
        };
        physics_world.sync_entity(entity, rb, transform, collider, collider_props, &config);
    }

    let static_rigidbody = Rigidbody3D {
        body_type: BodyType3D::Static,
        ..Rigidbody3D::default()
    };

    for (entity, collider_shape, collider_props, transform, parent) in child_collider_query.iter() {
        let Some(collider_shape) = collider_shape else {
            continue;
        };
        let Some(transform) = transform else {
            continue;
        };
        let owning_body =
            parent.and_then(|parent| resolve_owning_body(parent.0, &parent_map, &body_transforms));

        if let Some(body_entity) = owning_body {
            let Some(body_transform) = body_transforms.get(&body_entity).copied() else {
                continue;
            };
            if !physics_world.has_body(body_entity) {
                continue;
            }
            if physics_world.has_body(entity) {
                physics_world.remove_body(entity);
            }
            if rebuilt_collider_entities.contains(&entity) {
                physics_world.remove_collider(entity);
            }

            let local_position =
                body_transform.rotation.inverse() * (transform.position - body_transform.position);
            physics_world.sync_child_collider(
                entity,
                body_entity,
                collider_shape,
                collider_props,
                Some(local_position),
            );
        } else {
            let collider = (!rebuilt_collider_entities.contains(&entity)
                || !physics_world.has_body(entity))
            .then_some(collider_shape);
            physics_world.sync_entity(
                entity,
                &static_rigidbody,
                transform,
                collider,
                collider_props,
                &config,
            );
        }
    }
}

fn resolve_owning_body(
    start: Entity,
    parent_map: &HashMap<Entity, Entity>,
    body_transforms: &HashMap<Entity, GlobalTransform3D>,
) -> Option<Entity> {
    let mut current = start;
    for _ in 0..MAX_PARENT_CHAIN_DEPTH {
        if body_transforms.contains_key(&current) {
            return Some(current);
        }
        current = *parent_map.get(&current)?;
    }
    None
}
