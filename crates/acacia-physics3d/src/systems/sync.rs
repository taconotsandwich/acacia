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
/// Runs before `physics_sync` so newly-built rapier colliders pick up the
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
        let Some(body_handle) = physics_world.lookup_body(parent_entity) else {
            continue;
        };

        if physics_world.lookup_collider(entity).is_some()
            || rebuilt_collider_entities.contains(&entity)
        {
            continue;
        }

        let local_position = local_transform.map(|lt| lt.position);
        physics_world.sync_child_collider(
            entity,
            body_handle,
            collider_shape,
            collider_props,
            layers,
            local_position,
            &collision_matrix,
        );
    }
}

#[cfg(test)]
mod tests {
    use acacia_core::Entity;
    use glam::{Quat, Vec3};
    use rapier3d::prelude::*;

    use crate::components::{BodyType, Collider3D as EcsCollider, ColliderProps3D, Rigidbody3D};
    use crate::layers::{CollisionMatrix3D, Layers3D};
    use crate::resources::world::{body_type_to_rapier, build_rapier_body, build_rapier_collider};
    use crate::resources::{Physics3DConfig, PhysicsWorld3D};
    use acacia_ecs::GlobalTransform3D;

    fn make_transform(pos: Vec3) -> GlobalTransform3D {
        GlobalTransform3D {
            position: pos,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }

    fn make_dynamic_rb() -> Rigidbody3D {
        Rigidbody3D {
            body_type: BodyType::Dynamic,
            ..Rigidbody3D::default()
        }
    }

    fn default_matrix() -> CollisionMatrix3D {
        CollisionMatrix3D::all()
    }

    fn default_config() -> Physics3DConfig {
        Physics3DConfig::default()
    }

    #[test]
    fn body_type_to_rapier_dynamic() {
        let bt = body_type_to_rapier(BodyType::Dynamic);
        assert_eq!(bt, rapier3d::prelude::RigidBodyType::Dynamic);
    }

    #[test]
    fn body_type_to_rapier_kinematic() {
        let bt = body_type_to_rapier(BodyType::Kinematic);
        assert_eq!(bt, rapier3d::prelude::RigidBodyType::KinematicPositionBased);
    }

    #[test]
    fn body_type_to_rapier_static() {
        let bt = body_type_to_rapier(BodyType::Static);
        assert_eq!(bt, rapier3d::prelude::RigidBodyType::Fixed);
    }

    #[test]
    fn build_rapier_body_dynamic_position() {
        let rb = make_dynamic_rb();
        let transform = make_transform(Vec3::new(1.0, 2.0, 3.0));
        let body = build_rapier_body(&rb, &transform, &default_config());
        let pos = body.position().translation;
        assert!((pos.x - 1.0).abs() < 1e-5);
        assert!((pos.y - 2.0).abs() < 1e-5);
        assert!((pos.z - 3.0).abs() < 1e-5);
    }

    #[test]
    fn build_rapier_body_gravity_scale() {
        let rb = Rigidbody3D {
            gravity_scale: 0.5,
            ..make_dynamic_rb()
        };
        let body = build_rapier_body(&rb, &make_transform(Vec3::ZERO), &default_config());
        assert!((body.gravity_scale() - 0.5).abs() < 1e-6);
    }

    #[test]
    fn build_rapier_body_static_is_fixed() {
        let rb = Rigidbody3D {
            body_type: BodyType::Static,
            ..Rigidbody3D::default()
        };
        let body = build_rapier_body(&rb, &make_transform(Vec3::ZERO), &default_config());
        assert!(body.is_fixed());
    }

    #[test]
    fn build_rapier_body_kinematic() {
        let rb = Rigidbody3D {
            body_type: BodyType::Kinematic,
            ..Rigidbody3D::default()
        };
        let body = build_rapier_body(&rb, &make_transform(Vec3::ZERO), &default_config());
        assert!(body.is_kinematic());
    }

    #[test]
    fn build_rapier_collider_sphere() {
        let collider = EcsCollider::sphere(1.5);
        let rapier_col = build_rapier_collider(&collider, None, None, &default_matrix());
        assert!((rapier_col.shape().as_ball().unwrap().radius - 1.5).abs() < 1e-6);
    }

    #[test]
    fn build_rapier_collider_box() {
        let collider = EcsCollider::cuboid(Vec3::new(1.0, 2.0, 3.0));
        let rapier_col = build_rapier_collider(&collider, None, None, &default_matrix());
        let cuboid = rapier_col.shape().as_cuboid().unwrap();
        assert!((cuboid.half_extents.x - 1.0).abs() < 1e-6);
        assert!((cuboid.half_extents.y - 2.0).abs() < 1e-6);
        assert!((cuboid.half_extents.z - 3.0).abs() < 1e-6);
    }

    #[test]
    fn build_rapier_collider_capsule() {
        let collider = EcsCollider::capsule(1.0, 0.5);
        let rapier_col = build_rapier_collider(&collider, None, None, &default_matrix());
        assert!(rapier_col.shape().as_capsule().is_some());
    }

    #[test]
    fn build_rapier_collider_with_props() {
        let collider = EcsCollider::sphere(1.0);
        let props = ColliderProps3D {
            density: 2.5,
            is_trigger: true,
            ..ColliderProps3D::default()
        };
        let rapier_col = build_rapier_collider(&collider, Some(&props), None, &default_matrix());
        assert!(rapier_col.is_sensor());
    }

    #[test]
    fn build_rapier_collider_with_layers_sets_interaction_groups() {
        let matrix = CollisionMatrix3D::all();
        let layers = Layers3D::single(0);
        let collider = EcsCollider::sphere(1.0);
        let rapier_col = build_rapier_collider(&collider, None, Some(&layers), &matrix);
        let groups = rapier_col.collision_groups();
        assert_eq!(groups.memberships, Group::GROUP_1);
        assert_eq!(groups.filter, Group::ALL);
    }

    #[test]
    fn build_rapier_collider_layer_filtering_respects_matrix() {
        let mut matrix = CollisionMatrix3D::none();
        matrix.enable(0, 1);
        let layers = Layers3D::single(0);
        let collider = EcsCollider::sphere(1.0);
        let rapier_col = build_rapier_collider(&collider, None, Some(&layers), &matrix);
        let groups = rapier_col.collision_groups();
        assert_eq!(groups.memberships.bits(), 1 << 0);
        assert_eq!(groups.filter.bits(), 1 << 1);
    }

    #[test]
    fn sync_inserts_body_into_physics_world() {
        let mut world = PhysicsWorld3D::new();
        let entity = Entity::new(1, 1);
        let rb = make_dynamic_rb();
        let transform = make_transform(Vec3::new(0.0, 5.0, 0.0));

        let body = build_rapier_body(&rb, &transform, &default_config());
        world.insert_body(entity, body);

        assert_eq!(world.body_count(), 1);
        assert!(world.lookup_body(entity).is_some());
    }

    #[test]
    fn sync_inserts_collider_with_body() {
        let mut world = PhysicsWorld3D::new();
        let entity = Entity::new(1, 1);
        let rb = make_dynamic_rb();
        let transform = make_transform(Vec3::ZERO);
        let collider = EcsCollider::sphere(0.5);

        let body = build_rapier_body(&rb, &transform, &default_config());
        let body_handle = world.insert_body(entity, body);
        let rapier_col = build_rapier_collider(&collider, None, None, &default_matrix());
        world.insert_collider(entity, rapier_col, body_handle);

        assert_eq!(world.collider_count(), 1);
    }

    #[test]
    fn sync_does_not_duplicate_body() {
        let mut world = PhysicsWorld3D::new();
        let entity = Entity::new(1, 1);
        let rb = make_dynamic_rb();
        let transform = make_transform(Vec3::ZERO);

        let body = build_rapier_body(&rb, &transform, &default_config());
        world.insert_body(entity, body);
        assert_eq!(world.body_count(), 1);

        let already_has = world.lookup_body(entity).is_some();
        assert!(
            already_has,
            "body already exists, sync should update not insert"
        );
        assert_eq!(world.body_count(), 1);
    }

    #[test]
    fn ccd_disabled_by_default_on_built_body() {
        let rb = make_dynamic_rb();
        let body = build_rapier_body(&rb, &make_transform(Vec3::ZERO), &default_config());
        assert!(!body.is_ccd_enabled(), "CCD should be off by default");
    }

    #[test]
    fn ccd_enabled_propagates_to_rapier_body() {
        let rb = Rigidbody3D {
            ccd_enabled: true,
            ..make_dynamic_rb()
        };
        let body = build_rapier_body(&rb, &make_transform(Vec3::ZERO), &default_config());
        assert!(
            body.is_ccd_enabled(),
            "CCD flag should propagate to Rapier body"
        );
    }

    #[test]
    fn sleep_thresholds_applied_to_body() {
        let config = Physics3DConfig {
            linear_sleep_threshold: 0.2,
            angular_sleep_threshold: 0.3,
            ..Physics3DConfig::default()
        };
        let rb = make_dynamic_rb();
        let body = build_rapier_body(&rb, &make_transform(Vec3::ZERO), &config);
        assert!(
            (body.activation().normalized_linear_threshold - 0.2).abs() < 1e-6,
            "linear sleep threshold should be set"
        );
        assert!(
            (body.activation().angular_threshold - 0.3).abs() < 1e-6,
            "angular sleep threshold should be set"
        );
    }
}
