use acacia_core::Entity;
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::query::filter::{Changed, Without};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::tags::CollisionMatrices;
use acacia_ecs::{Active, GlobalTransform3D, LocalTransform3D};

use crate::components::Collider3D as EcsCollider;
use crate::components::{ColliderProps3D, Rigidbody3D};
use crate::layers::{CollisionMatrix3D, Layers3D};
use crate::resources::{Physics3DConfig, PhysicsWorld3D};

/// Apply the authored 3D collision matrix (published by project settings as
/// the dimension-agnostic [`CollisionMatrices`] bridge resource) into the
/// runtime [`CollisionMatrix3D`] resource consumed by collider construction.
///
/// Runs before `physics_sync` so newly-built colliders pick up the
/// authored layer filtering. The copy is gated on a value comparison, so it
/// is a no-op once the matrices agree (the common steady state) and for
/// projects that never authored a matrix (both stay all-collide). When the
/// bridge is absent the runtime matrix is left untouched, preserving its
/// all-collide default. Filtering applies on the next world load — colliders
/// built before a settings change keep their existing interaction groups.
pub fn apply_collision_matrix(
    bridge: Option<Res<CollisionMatrices>>,
    mut matrix: ResMut<CollisionMatrix3D>,
) {
    let Some(bridge) = bridge else {
        return;
    };
    if matrix.masks() != &bridge.matrix_3d {
        *matrix = CollisionMatrix3D::from_masks(bridge.matrix_3d);
    }
}

type SyncQuery<'w> = Query<
    'w,
    (
        Entity,
        &'static Rigidbody3D,
        &'static GlobalTransform3D,
        Option<&'static EcsCollider>,
        Option<&'static ColliderProps3D>,
        Option<&'static Layers3D>,
    ),
    Active,
>;

type ChildColliderQuery<'w> = Query<
    'w,
    (
        Entity,
        &'static EcsCollider,
        Option<&'static ColliderProps3D>,
        Option<&'static Layers3D>,
        &'static Parent,
        Option<&'static LocalTransform3D>,
    ),
    (Without<Rigidbody3D>, Active),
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
        Option<&'static Layers3D>,
    ),
    (Changed<EcsCollider>, Active),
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
        Option<&'static Layers3D>,
    ),
    (Changed<ColliderProps3D>, Active),
>;

pub fn physics_sync(
    query: SyncQuery<'_>,
    child_collider_query: ChildColliderQuery<'_>,
    changed_collider_query: ChangedColliderQuery<'_>,
    changed_props_query: ChangedPropsQuery<'_>,
    mut physics_world: ResMut<PhysicsWorld3D>,
    collision_matrix: Res<CollisionMatrix3D>,
    config: Res<Physics3DConfig>,
) {
    // -----------------------------------------------------------------------
    // Detect runtime collider shape changes and rebuild the Rapier collider.
    // -----------------------------------------------------------------------
    // Track entities whose colliders were just rebuilt so we don't re-process
    // them in the main sync loop below.
    let mut rebuilt_collider_entities = std::collections::HashSet::new();

    for (entity, collider_shape, collider_props, layers) in changed_collider_query.iter() {
        if physics_world.rebuild_collider(
            entity,
            collider_shape,
            collider_props,
            layers,
            &collision_matrix,
            true,
        ) {
            rebuilt_collider_entities.insert(entity);
        }
    }

    // -----------------------------------------------------------------------
    // Detect runtime ColliderProps3D changes (density, trigger, material) and
    // rebuild the Rapier collider to update mass properties.
    // -----------------------------------------------------------------------
    for (entity, collider_shape, collider_props, layers) in changed_props_query.iter() {
        if rebuilt_collider_entities.contains(&entity) {
            continue;
        }
        let Some(collider_shape) = collider_shape else {
            continue;
        };
        if physics_world.rebuild_collider(
            entity,
            collider_shape,
            Some(collider_props),
            layers,
            &collision_matrix,
            false,
        ) {
            rebuilt_collider_entities.insert(entity);
        }
    }

    for (entity, rb, transform, collider, collider_props, layers) in query.iter() {
        // Skip collider creation if this entity's collider was already rebuilt
        // by the changed-collider loop above.
        let collider = if rebuilt_collider_entities.contains(&entity) {
            None
        } else {
            collider
        };
        physics_world.sync_entity(
            entity,
            rb,
            transform,
            collider,
            collider_props,
            layers,
            &collision_matrix,
            &config,
        );
    }

    for (entity, collider_shape, collider_props, layers, parent, local_transform) in
        child_collider_query.iter()
    {
        let parent_entity = parent.0;
        if !physics_world.has_body(parent_entity) {
            continue;
        }

        if physics_world.has_collider(entity) || rebuilt_collider_entities.contains(&entity) {
            continue;
        }

        let local_position = local_transform.map(|lt| lt.position);
        physics_world.sync_child_collider(
            entity,
            parent_entity,
            collider_shape,
            collider_props,
            layers,
            local_position,
            &collision_matrix,
        );
    }
}
