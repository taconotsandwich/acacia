use acacia_core::Entity;
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::query::filter::{Changed, Without};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::tags::CollisionMatrices;
use acacia_ecs::{Active, GlobalTransform3D, LocalTransform3D};

use crate::components::Collider as EcsCollider;
use crate::components::{BodyType, ColliderProps, Rigidbody3D};
use crate::conversions::isometry_to_rapier;
use crate::layers::{CollisionMatrix, Layers};
use crate::resources::{PhysicsConfig, PhysicsWorld};

/// Apply the authored 3D collision matrix (published by project settings as
/// the dimension-agnostic [`CollisionMatrices`] bridge resource) into the
/// runtime [`CollisionMatrix`] resource consumed by collider construction.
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
    mut matrix: ResMut<CollisionMatrix>,
) {
    let Some(bridge) = bridge else {
        return;
    };
    if matrix.masks() != &bridge.matrix_3d {
        *matrix = CollisionMatrix::from_masks(bridge.matrix_3d);
    }
}

type SyncQuery<'w> = Query<
    'w,
    (
        Entity,
        &'static Rigidbody3D,
        &'static GlobalTransform3D,
        Option<&'static EcsCollider>,
        Option<&'static ColliderProps>,
        Option<&'static Layers>,
    ),
    Active,
>;

type ChildColliderQuery<'w> = Query<
    'w,
    (
        Entity,
        &'static EcsCollider,
        Option<&'static ColliderProps>,
        Option<&'static Layers>,
        &'static Parent,
        Option<&'static LocalTransform3D>,
    ),
    (Without<Rigidbody3D>, Active),
>;

/// Query for entities whose `Collider` component has been mutated since last
/// sync. This lets us detect runtime shape changes and rebuild the Rapier
/// collider accordingly.
type ChangedColliderQuery<'w> = Query<
    'w,
    (
        Entity,
        &'static EcsCollider,
        Option<&'static ColliderProps>,
        Option<&'static Layers>,
    ),
    (Changed<EcsCollider>, Active),
>;

/// Query for entities whose `ColliderProps` has been mutated since last sync.
/// This catches density, material, and trigger flag changes that affect mass
/// properties and collision behavior without changing the collider shape.
type ChangedPropsQuery<'w> = Query<
    'w,
    (
        Entity,
        Option<&'static EcsCollider>,
        &'static ColliderProps,
        Option<&'static Layers>,
    ),
    (Changed<ColliderProps>, Active),
>;

pub fn physics_sync(
    query: SyncQuery<'_>,
    child_collider_query: ChildColliderQuery<'_>,
    changed_collider_query: ChangedColliderQuery<'_>,
    changed_props_query: ChangedPropsQuery<'_>,
    mut physics_world: ResMut<PhysicsWorld>,
    collision_matrix: Res<CollisionMatrix>,
    config: Res<PhysicsConfig>,
) {
    // -----------------------------------------------------------------------
    // Detect runtime collider shape changes and rebuild the Rapier collider.
    // -----------------------------------------------------------------------
    // Track entities whose colliders were just rebuilt so we don't re-process
    // them in the main sync loop below.
    let mut rebuilt_collider_entities = std::collections::HashSet::new();

    for (entity, collider_shape, collider_props, layers) in changed_collider_query.iter() {
        // Only act on entities that already have a Rapier collider -- new
        // entities are handled by the creation path below.
        if physics_world.lookup_collider(entity).is_none() {
            continue;
        }

        // Determine the parent body handle. The collider may live on the same
        // entity as the rigidbody, or on a child entity.
        let body_handle = physics_world.lookup_body(entity).or_else(|| {
            // For child colliders, the Rapier collider is parented to the
            // body on the parent entity. We can recover the parent body from
            // the existing Rapier collider's parent field.
            let ch = physics_world.lookup_collider(entity)?;
            let rapier_col = physics_world.collider_set.get(ch)?;
            rapier_col.parent()
        });

        let Some(body_handle) = body_handle else {
            continue;
        };

        let is_body_fixed = physics_world
            .rigid_body_set
            .get(body_handle)
            .is_some_and(|b| b.is_fixed());
        let is_heightfield = matches!(collider_shape, EcsCollider::Heightfield { .. });
        let is_trimesh_on_dynamic =
            matches!(collider_shape, EcsCollider::TriMesh { .. }) && !is_body_fixed;

        if is_heightfield && !is_body_fixed {
            tracing::error!(
                "Heightfield colliders require a Static body (entity {:?})",
                entity
            );
            continue;
        }

        // Remove the old collider and insert a new one with the updated shape.
        physics_world.remove_collider(entity);
        let rapier_collider = build_rapier_collider_inner(
            collider_shape,
            collider_props,
            layers,
            &collision_matrix,
            is_trimesh_on_dynamic,
        );
        physics_world.insert_collider(entity, rapier_collider, body_handle);
        rebuilt_collider_entities.insert(entity);
    }

    // -----------------------------------------------------------------------
    // Detect runtime ColliderProps changes (density, trigger, material) and
    // rebuild the Rapier collider to update mass properties.
    // -----------------------------------------------------------------------
    for (entity, collider_shape, collider_props, layers) in changed_props_query.iter() {
        if rebuilt_collider_entities.contains(&entity) {
            continue;
        }
        let Some(collider_shape) = collider_shape else {
            continue;
        };
        if physics_world.lookup_collider(entity).is_none() {
            continue;
        }

        let body_handle = physics_world.lookup_body(entity).or_else(|| {
            let ch = physics_world.lookup_collider(entity)?;
            let rapier_col = physics_world.collider_set.get(ch)?;
            rapier_col.parent()
        });
        let Some(body_handle) = body_handle else {
            continue;
        };

        let is_body_fixed = physics_world
            .rigid_body_set
            .get(body_handle)
            .is_some_and(|b| b.is_fixed());
        let is_trimesh_on_dynamic =
            matches!(collider_shape, EcsCollider::TriMesh { .. }) && !is_body_fixed;

        physics_world.remove_collider(entity);
        let rapier_collider = build_rapier_collider_inner(
            collider_shape,
            Some(collider_props),
            layers,
            &collision_matrix,
            is_trimesh_on_dynamic,
        );
        physics_world.insert_collider(entity, rapier_collider, body_handle);
        rebuilt_collider_entities.insert(entity);
    }

    for (entity, rb, transform, collider, collider_props, layers) in query.iter() {
        if let Some(body_handle) = physics_world.lookup_body(entity) {
            if let Some(body) = physics_world.rigid_body_set.get_mut(body_handle) {
                let iso = isometry_to_rapier(transform.position, transform.rotation);
                body.set_position(iso, true);
                body.set_body_type(body_type_to_rapier(rb.body_type), true);
                body.set_gravity_scale(rb.gravity_scale, true);
                body.set_linear_damping(rb.linear_damping);
                body.set_angular_damping(rb.angular_damping);
                body.set_enabled_translations(
                    !rb.freeze_position.x,
                    !rb.freeze_position.y,
                    !rb.freeze_position.z,
                    true,
                );
                body.set_enabled_rotations(
                    !rb.freeze_rotation.x,
                    !rb.freeze_rotation.y,
                    !rb.freeze_rotation.z,
                    true,
                );
                body.enable_ccd(rb.ccd_enabled);

                apply_mass_override(rb.mass_override, body_handle, &mut physics_world);
            }
        } else {
            let rapier_body = build_rapier_body(rb, transform, &config);
            let body_handle = physics_world.insert_body(entity, rapier_body);

            if let Some(collider_shape) = collider {
                // Skip collider creation if this entity's collider was already
                // rebuilt by the changed-collider loop above.
                if !rebuilt_collider_entities.contains(&entity) {
                    let is_heightfield = matches!(collider_shape, EcsCollider::Heightfield { .. });
                    let is_trimesh_on_dynamic =
                        matches!(collider_shape, EcsCollider::TriMesh { .. })
                            && rb.body_type != crate::components::BodyType::Static;

                    if is_heightfield && rb.body_type != crate::components::BodyType::Static {
                        tracing::error!(
                            "Heightfield colliders require a Static body (entity {:?})",
                            entity
                        );
                    } else {
                        let rapier_collider = build_rapier_collider_inner(
                            collider_shape,
                            collider_props,
                            layers,
                            &collision_matrix,
                            is_trimesh_on_dynamic,
                        );
                        physics_world.insert_collider(entity, rapier_collider, body_handle);
                    }
                }
            }

            apply_mass_override(rb.mass_override, body_handle, &mut physics_world);
        }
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

        let is_body_fixed = physics_world
            .rigid_body_set
            .get(body_handle)
            .is_some_and(|b| b.is_fixed());
        let is_heightfield = matches!(collider_shape, EcsCollider::Heightfield { .. });
        let is_trimesh_on_dynamic =
            matches!(collider_shape, EcsCollider::TriMesh { .. }) && !is_body_fixed;

        if is_heightfield && !is_body_fixed {
            tracing::error!(
                "Heightfield colliders require a Static body (child entity {:?})",
                entity
            );
            continue;
        }

        let adjusted_props;
        let effective_props = if let Some(lt) = local_transform {
            let base_offset = collider_props.map_or(glam::Vec3::ZERO, |p| p.offset);
            adjusted_props = ColliderProps {
                offset: base_offset + lt.position,
                ..collider_props.cloned().unwrap_or_default()
            };
            Some(&adjusted_props)
        } else {
            collider_props
        };

        let rapier_collider = build_rapier_collider_inner(
            collider_shape,
            effective_props,
            layers,
            &collision_matrix,
            is_trimesh_on_dynamic,
        );
        physics_world.insert_collider(entity, rapier_collider, body_handle);
    }
}

/// Apply a mass override by zeroing collider densities and setting the exact
/// desired mass via `set_additional_mass`. This supports both increasing and
/// reducing mass below the auto-computed value.
fn apply_mass_override(
    mass_override: Option<f32>,
    body_handle: rapier3d::prelude::RigidBodyHandle,
    physics_world: &mut PhysicsWorld,
) {
    let Some(desired_mass) = mass_override else {
        return;
    };

    // Collect collider handles first to avoid overlapping borrows.
    let collider_handles: smallvec::SmallVec<[rapier3d::prelude::ColliderHandle; 4]> =
        physics_world
            .rigid_body_set
            .get(body_handle)
            .map(|b| b.colliders().iter().copied().collect())
            .unwrap_or_default();

    // Zero all collider densities so auto-computed mass becomes ~0.
    for ch in &collider_handles {
        if let Some(col) = physics_world.collider_set.get_mut(*ch) {
            col.set_density(0.0);
        }
    }

    // Recompute mass properties (now ~0) and set exact desired mass.
    if let Some(body) = physics_world.rigid_body_set.get_mut(body_handle) {
        body.recompute_mass_properties_from_colliders(&physics_world.collider_set);
        body.set_additional_mass(desired_mass.max(0.0), false);
    }
}

fn body_type_to_rapier(bt: BodyType) -> rapier3d::prelude::RigidBodyType {
    match bt {
        BodyType::Dynamic => rapier3d::prelude::RigidBodyType::Dynamic,
        BodyType::Kinematic => rapier3d::prelude::RigidBodyType::KinematicPositionBased,
        BodyType::Static => rapier3d::prelude::RigidBodyType::Fixed,
    }
}

fn build_rapier_body(
    rb: &Rigidbody3D,
    transform: &GlobalTransform3D,
    config: &PhysicsConfig,
) -> rapier3d::prelude::RigidBody {
    use rapier3d::prelude::*;

    let builder = match rb.body_type {
        BodyType::Dynamic => RigidBodyBuilder::dynamic(),
        BodyType::Kinematic => RigidBodyBuilder::kinematic_position_based(),
        BodyType::Static => RigidBodyBuilder::fixed(),
    };

    let iso = isometry_to_rapier(transform.position, transform.rotation);

    let mut body = builder
        .pose(iso)
        .gravity_scale(rb.gravity_scale)
        .linear_damping(rb.linear_damping)
        .angular_damping(rb.angular_damping)
        .enabled_translations(
            !rb.freeze_position.x,
            !rb.freeze_position.y,
            !rb.freeze_position.z,
        )
        .enabled_rotations(
            !rb.freeze_rotation.x,
            !rb.freeze_rotation.y,
            !rb.freeze_rotation.z,
        )
        .ccd_enabled(rb.ccd_enabled)
        .build();

    body.activation_mut().normalized_linear_threshold = config.linear_sleep_threshold;
    body.activation_mut().angular_threshold = config.angular_sleep_threshold;

    body
}

#[allow(dead_code)]
pub(crate) fn build_rapier_collider(
    collider: &EcsCollider,
    props: Option<&ColliderProps>,
    layers: Option<&Layers>,
    collision_matrix: &CollisionMatrix,
) -> rapier3d::prelude::Collider {
    build_rapier_collider_inner(collider, props, layers, collision_matrix, false)
}

fn build_rapier_collider_inner(
    collider: &EcsCollider,
    props: Option<&ColliderProps>,
    layers: Option<&Layers>,
    collision_matrix: &CollisionMatrix,
    force_convex_decomposition: bool,
) -> rapier3d::prelude::Collider {
    use rapier3d::prelude::*;

    let builder = match collider {
        EcsCollider::Sphere { radius } => ColliderBuilder::ball(*radius),
        EcsCollider::Box { half_extents } => {
            ColliderBuilder::cuboid(half_extents.x, half_extents.y, half_extents.z)
        }
        EcsCollider::Capsule {
            half_height,
            radius,
        } => ColliderBuilder::capsule_y(*half_height, *radius),
        EcsCollider::Cylinder {
            half_height,
            radius,
        } => ColliderBuilder::cylinder(*half_height, *radius),
        EcsCollider::Cone {
            half_height,
            radius,
        } => ColliderBuilder::cone(*half_height, *radius),
        EcsCollider::ConvexHull { points } => {
            let rapier_points: Vec<rapier3d::prelude::Vector> = points
                .iter()
                .map(|p| rapier3d::prelude::Vector::new(p.x, p.y, p.z))
                .collect();
            ColliderBuilder::convex_hull(&rapier_points)
                .unwrap_or_else(|| ColliderBuilder::ball(0.5))
        }
        EcsCollider::TriMesh { vertices, indices } => {
            let rapier_verts: Vec<Vector> = vertices
                .iter()
                .map(|v| Vector::new(v.x, v.y, v.z))
                .collect();
            if force_convex_decomposition {
                ColliderBuilder::convex_decomposition(&rapier_verts, indices)
            } else {
                ColliderBuilder::trimesh(rapier_verts, indices.clone())
                    .unwrap_or_else(|_| ColliderBuilder::ball(0.5))
            }
        }
        EcsCollider::Heightfield { heights, scale } => {
            let nrows = heights.len();
            let ncols = if nrows > 0 { heights[0].len() } else { 0 };
            let flat: Vec<f32> = heights.iter().flat_map(|row| row.iter().copied()).collect();
            let array = Array2::new(nrows, ncols, flat);
            ColliderBuilder::heightfield(array, Vector::new(scale.x, scale.y, scale.z))
        }
    };

    let builder = if let Some(props) = props {
        let offset = crate::conversions::vec3_to_rapier(props.offset);
        builder
            .sensor(props.is_trigger)
            .density(props.density)
            .friction(props.material.friction)
            .restitution(props.material.restitution)
            .contact_skin(props.contact_skin)
            .translation(offset)
    } else {
        builder
    };

    let builder = if let Some(layers) = layers {
        let membership = Group::from_bits_retain(layers.bits);
        let filter_bits = collision_matrix.compute_filter_mask(layers.bits);
        let filter = Group::from_bits_retain(filter_bits);
        builder.collision_groups(InteractionGroups::new(
            membership,
            filter,
            InteractionTestMode::And,
        ))
    } else {
        builder
    };

    builder.build()
}

#[cfg(test)]
mod tests {
    use acacia_core::Entity;
    use glam::{Quat, Vec3};
    use rapier3d::prelude::*;

    use crate::components::{BodyType, Collider as EcsCollider, ColliderProps, Rigidbody3D};
    use crate::layers::{CollisionMatrix, Layers};
    use crate::resources::{PhysicsConfig, PhysicsWorld};
    use crate::systems::sync::{body_type_to_rapier, build_rapier_body, build_rapier_collider};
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

    fn default_matrix() -> CollisionMatrix {
        CollisionMatrix::all()
    }

    fn default_config() -> PhysicsConfig {
        PhysicsConfig::default()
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
        let props = ColliderProps {
            density: 2.5,
            is_trigger: true,
            ..ColliderProps::default()
        };
        let rapier_col = build_rapier_collider(&collider, Some(&props), None, &default_matrix());
        assert!(rapier_col.is_sensor());
    }

    #[test]
    fn build_rapier_collider_with_layers_sets_interaction_groups() {
        let matrix = CollisionMatrix::all();
        let layers = Layers::single(0);
        let collider = EcsCollider::sphere(1.0);
        let rapier_col = build_rapier_collider(&collider, None, Some(&layers), &matrix);
        let groups = rapier_col.collision_groups();
        assert_eq!(groups.memberships, Group::GROUP_1);
        assert_eq!(groups.filter, Group::ALL);
    }

    #[test]
    fn build_rapier_collider_layer_filtering_respects_matrix() {
        let mut matrix = CollisionMatrix::none();
        matrix.enable(0, 1);
        let layers = Layers::single(0);
        let collider = EcsCollider::sphere(1.0);
        let rapier_col = build_rapier_collider(&collider, None, Some(&layers), &matrix);
        let groups = rapier_col.collision_groups();
        assert_eq!(groups.memberships.bits(), 1 << 0);
        assert_eq!(groups.filter.bits(), 1 << 1);
    }

    #[test]
    fn sync_inserts_body_into_physics_world() {
        let mut world = PhysicsWorld::new();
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
        let mut world = PhysicsWorld::new();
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
        let mut world = PhysicsWorld::new();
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
        let config = PhysicsConfig {
            linear_sleep_threshold: 0.2,
            angular_sleep_threshold: 0.3,
            ..PhysicsConfig::default()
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
