use acacia_core::engine::EntityBits;
use acacia_core::engine::ToGlam;
use acacia_core::{BVec3, BodyType, Entity, Quaternion, Vector3};
use rapier3d::prelude::*;

use crate::backend::RapierBackend3D;
use crate::backend::builders::{build_rapier_body, build_rapier_collider};
use acacia_ecs::{CollisionFilter, WorldTransform3D};
use acacia_physics_rapier::dim3::body_type_to_rapier;
use acacia_physics3d::queries::PhysicsQueryFilter3D;
use acacia_physics3d::{Collider3D, ColliderShape3D, PhysicsBackend3D, PhysicsSettings3D, Rigidbody3D};

fn make_transform(pos: Vector3) -> WorldTransform3D {
    acacia_ecs::engine::world_transform_3d(pos.to_glam(), Quaternion::IDENTITY.to_glam(), Vector3::ONE.to_glam())
}

fn make_dynamic_rb() -> Rigidbody3D {
    Rigidbody3D::default().with_body_type(BodyType::Dynamic)
}

fn default_config() -> PhysicsSettings3D {
    PhysicsSettings3D::default()
}

fn sphere_collider(radius: f32) -> Collider3D {
    Collider3D::default().with_shape(ColliderShape3D::Sphere { radius })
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
    let transform = make_transform(Vector3::new(1.0, 2.0, 3.0));
    let body = build_rapier_body(&rb, &transform, &default_config());
    let pos = body.position().translation;
    assert!((pos.x - 1.0).abs() < 1e-5);
    assert!((pos.y - 2.0).abs() < 1e-5);
    assert!((pos.z - 3.0).abs() < 1e-5);
}

#[test]
fn build_rapier_body_gravity_scale() {
    let rb = make_dynamic_rb().with_gravity_scale(0.5);
    let body = build_rapier_body(&rb, &make_transform(Vector3::ZERO), &default_config());
    assert!((body.gravity_scale() - 0.5).abs() < 1e-6);
}

#[test]
fn build_rapier_body_static_is_fixed() {
    let rb = Rigidbody3D::default().with_body_type(BodyType::Static);
    let body = build_rapier_body(&rb, &make_transform(Vector3::ZERO), &default_config());
    assert!(body.is_fixed());
}

#[test]
fn build_rapier_body_kinematic() {
    let rb = Rigidbody3D::default().with_body_type(BodyType::Kinematic);
    let body = build_rapier_body(&rb, &make_transform(Vector3::ZERO), &default_config());
    assert!(body.is_kinematic());
}

#[test]
fn build_rapier_collider_sphere() {
    let collider = sphere_collider(1.5);
    let rapier_col = build_rapier_collider(&collider);
    assert!((rapier_col.shape().as_ball().unwrap().radius - 1.5).abs() < 1e-6);
}

#[test]
fn build_rapier_collider_box() {
    let collider = Collider3D::default().with_shape(ColliderShape3D::Box {
        half_extents: Vector3::new(1.0, 2.0, 3.0),
    });
    let rapier_col = build_rapier_collider(&collider);
    let cuboid = rapier_col.shape().as_cuboid().unwrap();
    assert!((cuboid.half_extents.x - 1.0).abs() < 1e-6);
    assert!((cuboid.half_extents.y - 2.0).abs() < 1e-6);
    assert!((cuboid.half_extents.z - 3.0).abs() < 1e-6);
}

#[test]
fn build_rapier_collider_capsule() {
    let collider = Collider3D::default().with_shape(ColliderShape3D::Capsule {
        half_height: 1.0,
        radius: 0.5,
    });
    let rapier_col = build_rapier_collider(&collider);
    assert!(rapier_col.shape().as_capsule().is_some());
}

#[test]
fn build_rapier_collider_cylinder() {
    let collider = Collider3D::default().with_shape(ColliderShape3D::Cylinder {
        half_height: 1.0,
        radius: 0.5,
    });
    let rapier_col = build_rapier_collider(&collider);
    assert!(rapier_col.shape().as_cylinder().is_some());
}

#[test]
fn build_rapier_collider_cone() {
    let collider = Collider3D::default().with_shape(ColliderShape3D::Cone {
        half_height: 1.0,
        radius: 0.5,
    });
    let rapier_col = build_rapier_collider(&collider);
    assert!(rapier_col.shape().as_cone().is_some());
}

#[test]
fn build_rapier_collider_convex_hull() {
    let collider = Collider3D::default().with_shape(ColliderShape3D::ConvexHull {
        points: vec![Vector3::ZERO, Vector3::UNIT_X, Vector3::UNIT_Y, Vector3::UNIT_Z],
    });
    let rapier_col = build_rapier_collider(&collider);
    assert!(rapier_col.shape().as_convex_polyhedron().is_some());
}

#[test]
fn build_rapier_collider_heightfield() {
    let collider = Collider3D::default().with_shape(ColliderShape3D::Heightfield {
        heights: vec![vec![0.0, 0.0], vec![0.0, 0.0]],
        scale: Vector3::new(4.0, 1.0, 4.0),
    });
    let rapier_col = build_rapier_collider(&collider);
    assert!(rapier_col.shape().as_heightfield().is_some());
}

#[test]
fn build_rapier_collider_with_properties() {
    let collider = sphere_collider(1.0).with_density(2.5).with_is_trigger(true);
    let rapier_col = build_rapier_collider(&collider);
    assert!(rapier_col.is_sensor());
}

#[test]
fn build_rapier_collider_with_layers_sets_interaction_groups() {
    let collider = sphere_collider(1.0);
    let rapier_col = build_rapier_collider(&collider);
    let groups = rapier_col.collision_groups();
    assert_eq!(groups.memberships, Group::GROUP_1);
    assert_eq!(groups.filter, Group::ALL);
}

#[test]
fn build_rapier_collider_layer_filtering_uses_own_mask() {
    let collider = sphere_collider(1.0).with_filter(acacia_ecs::CollisionFilter { membership: 1, mask: 2 });
    let rapier_col = build_rapier_collider(&collider);
    let groups = rapier_col.collision_groups();
    assert_eq!(groups.memberships.bits(), 1 << 0);
    assert_eq!(groups.filter.bits(), 1 << 1);
}

#[test]
fn sync_inserts_body_into_physics_world() {
    let mut world = RapierBackend3D::new();
    let entity = Entity::new(1, 1);
    let rb = make_dynamic_rb();
    let transform = make_transform(Vector3::new(0.0, 5.0, 0.0));

    let body = build_rapier_body(&rb, &transform, &default_config());
    world.insert_body(entity, body);

    assert_eq!(world.body_count(), 1);
    assert!(world.lookup_body(entity).is_some());
}

#[test]
fn sync_inserts_collider_with_body() {
    let mut world = RapierBackend3D::new();
    let entity = Entity::new(1, 1);
    let rb = make_dynamic_rb();
    let transform = make_transform(Vector3::ZERO);
    let collider = sphere_collider(0.5);

    let body = build_rapier_body(&rb, &transform, &default_config());
    let body_handle = world.insert_body(entity, body);
    let rapier_col = build_rapier_collider(&collider);
    world.insert_collider(entity, rapier_col, body_handle);

    assert_eq!(world.collider_count(), 1);
}

#[test]
fn sync_does_not_duplicate_body() {
    let mut world = RapierBackend3D::new();
    let entity = Entity::new(1, 1);
    let rb = make_dynamic_rb();
    let transform = make_transform(Vector3::ZERO);

    let body = build_rapier_body(&rb, &transform, &default_config());
    world.insert_body(entity, body);
    assert_eq!(world.body_count(), 1);

    let already_has = world.lookup_body(entity).is_some();
    assert!(already_has, "body already exists, sync should update not insert");
    assert_eq!(world.body_count(), 1);
}

#[test]
fn ccd_disabled_by_default_on_built_body() {
    let rb = make_dynamic_rb();
    let body = build_rapier_body(&rb, &make_transform(Vector3::ZERO), &default_config());
    assert!(!body.is_ccd_enabled(), "CCD should be off by default");
}

#[test]
fn ccd_enabled_propagates_to_rapier_body() {
    let rb = make_dynamic_rb().with_ccd_enabled(true);
    let body = build_rapier_body(&rb, &make_transform(Vector3::ZERO), &default_config());
    assert!(body.is_ccd_enabled(), "CCD flag should propagate to Rapier body");
}

#[test]
fn sleep_thresholds_applied_to_body() {
    let config = PhysicsSettings3D {
        linear_sleep_threshold: 0.2,
        angular_sleep_threshold: 0.3,
        ..PhysicsSettings3D::default()
    };
    let rb = make_dynamic_rb();
    let body = build_rapier_body(&rb, &make_transform(Vector3::ZERO), &config);
    assert!(
        (body.activation().normalized_linear_threshold - 0.2).abs() < 1e-6,
        "linear sleep threshold should be set"
    );
    assert!(
        (body.activation().angular_threshold - 0.3).abs() < 1e-6,
        "angular sleep threshold should be set"
    );
}

#[test]
fn sync_applies_each_changed_setting_to_an_existing_body() {
    let mut backend = RapierBackend3D::new();
    let entity = Entity::new(1, 1);
    let config = default_config();
    let mut rb = make_dynamic_rb();
    let mut transform = make_transform(Vector3::ZERO);
    backend.sync_entity(entity, &rb, &transform, None, &config);

    // Each field changes alone, so a sync that skips unchanged bodies must
    // still see every one of them.
    transform = acacia_ecs::engine::world_transform_3d(
        Vector3::new(1.0, 2.0, 3.0).to_glam(),
        transform.rotation().to_glam(),
        transform.scale().to_glam(),
    );
    backend.sync_entity(entity, &rb, &transform, None, &config);
    let position = backend.body(entity).unwrap().position().translation;
    assert_eq!((position.x, position.y, position.z), (1.0, 2.0, 3.0));

    rb.set_gravity_scale(0.25);
    backend.sync_entity(entity, &rb, &transform, None, &config);
    assert_eq!(backend.body(entity).unwrap().gravity_scale(), 0.25);

    rb.set_linear_damping(0.5);
    backend.sync_entity(entity, &rb, &transform, None, &config);
    assert_eq!(backend.body(entity).unwrap().linear_damping(), 0.5);

    rb.set_angular_damping(0.75);
    backend.sync_entity(entity, &rb, &transform, None, &config);
    assert_eq!(backend.body(entity).unwrap().angular_damping(), 0.75);

    rb.set_freeze_position(BVec3::new(false, true, false));
    backend.sync_entity(entity, &rb, &transform, None, &config);
    assert_eq!(
        backend.body(entity).unwrap().locked_axes(),
        LockedAxes::TRANSLATION_LOCKED_Y
    );

    rb.set_freeze_rotation(BVec3::new(true, false, false));
    backend.sync_entity(entity, &rb, &transform, None, &config);
    assert_eq!(
        backend.body(entity).unwrap().locked_axes(),
        LockedAxes::TRANSLATION_LOCKED_Y | LockedAxes::ROTATION_LOCKED_X
    );

    rb.set_ccd_enabled(true);
    backend.sync_entity(entity, &rb, &transform, None, &config);
    assert!(backend.body(entity).unwrap().is_ccd_enabled());

    rb.set_body_type(BodyType::Kinematic);
    backend.sync_entity(entity, &rb, &transform, None, &config);
    assert_eq!(
        backend.body(entity).unwrap().body_type(),
        RigidBodyType::KinematicPositionBased
    );
}

#[test]
fn sync_leaves_unchanged_sleeping_body_asleep() {
    let mut backend = RapierBackend3D::new();
    let entity = Entity::new(1, 1);
    let config = default_config();
    let rb = make_dynamic_rb();
    let transform = make_transform(Vector3::new(1.0, 2.0, 3.0));

    backend.sync_entity(entity, &rb, &transform, None, &config);
    backend.sleep(entity);
    assert_eq!(backend.is_sleeping(entity), Some(true));

    backend.sync_entity(entity, &rb, &transform, None, &config);
    assert_eq!(
        backend.is_sleeping(entity),
        Some(true),
        "unchanged sync_entity must not wake a sleeping body"
    );
}

#[test]
fn sync_updates_freeze_position_z_and_resets_kinematic_next_position() {
    let mut backend = RapierBackend3D::new();
    let entity = Entity::new(2, 1);
    let config = default_config();
    let mut rb = Rigidbody3D::default().with_body_type(BodyType::Kinematic);
    let transform = make_transform(Vector3::ZERO);

    backend.sync_entity(entity, &rb, &transform, None, &config);
    backend.move_position(entity, Vector3::new(7.0, 0.0, 0.0));
    backend.sync_entity(entity, &rb, &transform, None, &config);
    let next = backend.body(entity).unwrap().next_position().translation;
    assert!(
        next.x.abs() < 1e-6 && next.y.abs() < 1e-6 && next.z.abs() < 1e-6,
        "sync_entity should reset mismatched kinematic next_position, got {next:?}"
    );

    rb.set_freeze_position(BVec3::new(false, false, true));
    backend.sync_entity(entity, &rb, &transform, None, &config);
    assert_eq!(
        backend.body(entity).unwrap().locked_axes(),
        LockedAxes::TRANSLATION_LOCKED_Z
    );
}

#[test]
fn sync_entity_updates_changed_collider_collision_groups() {
    let mut backend = RapierBackend3D::new();
    let entity = Entity::new(3, 1);
    let config = PhysicsSettings3D {
        gravity: Vector3::ZERO,
        ..default_config()
    };
    let rb = Rigidbody3D::default().with_body_type(BodyType::Static);
    let transform = make_transform(Vector3::new(0.0, 0.0, 5.0));
    let collider_a = sphere_collider(1.0).with_filter(CollisionFilter {
        membership: 1,
        mask: u32::MAX,
    });
    let collider_b = sphere_collider(1.0).with_filter(CollisionFilter {
        membership: 2,
        mask: u32::MAX,
    });

    backend.sync_entity(entity, &rb, &transform, Some(&collider_a), &config);
    backend.step(&config);
    assert!(
        backend
            .raycast(
                Vector3::ZERO,
                Vector3::UNIT_Z,
                10.0,
                PhysicsQueryFilter3D {
                    layers: Some(acacia_physics3d::PhysicsLayerMask::new(1)),
                    ..Default::default()
                },
            )
            .is_some()
    );
    assert!(
        backend
            .raycast(
                Vector3::ZERO,
                Vector3::UNIT_Z,
                10.0,
                PhysicsQueryFilter3D {
                    layers: Some(acacia_physics3d::PhysicsLayerMask::new(2)),
                    ..Default::default()
                },
            )
            .is_none()
    );

    backend.sync_entity(entity, &rb, &transform, Some(&collider_b), &config);
    backend.step(&config);
    assert!(
        backend
            .raycast(
                Vector3::ZERO,
                Vector3::UNIT_Z,
                10.0,
                PhysicsQueryFilter3D {
                    layers: Some(acacia_physics3d::PhysicsLayerMask::new(2)),
                    ..Default::default()
                },
            )
            .is_some(),
        "updated collision groups should match new layer mask"
    );
    assert!(
        backend
            .raycast(
                Vector3::ZERO,
                Vector3::UNIT_Z,
                10.0,
                PhysicsQueryFilter3D {
                    layers: Some(acacia_physics3d::PhysicsLayerMask::new(1)),
                    ..Default::default()
                },
            )
            .is_none(),
        "old collision group bit should no longer match"
    );
}

#[test]
fn sync_entity_removes_the_collider_of_a_body_that_lost_it() {
    let mut backend = RapierBackend3D::new();
    let entity = Entity::new(10, 1);
    let config = default_config();
    let rb = make_dynamic_rb();
    let transform = make_transform(Vector3::ZERO);
    backend.sync_entity(entity, &rb, &transform, Some(&sphere_collider(0.5)), &config);
    assert!(backend.has_collider(entity));

    backend.sync_entity(entity, &rb, &transform, None, &config);

    assert!(
        !backend.has_collider(entity),
        "a body synced without a collider must give up the one it had"
    );
    assert_eq!(backend.collider_count(), 0);
    assert!(backend.has_body(entity), "the body stays");
}

#[test]
fn heightfield_collider_builds_and_receives_raycast() {
    let mut backend = RapierBackend3D::new();
    let entity = Entity::new(4, 1);
    let config = default_config();
    let rb = Rigidbody3D::default().with_body_type(BodyType::Static);
    let heightfield = Collider3D::default().with_shape(ColliderShape3D::Heightfield {
        heights: vec![vec![0.0, 0.0], vec![0.0, 0.0]],
        scale: Vector3::new(4.0, 1.0, 4.0),
    });

    backend.sync_entity(entity, &rb, &make_transform(Vector3::ZERO), Some(&heightfield), &config);
    backend.step(&config);

    let hit = backend
        .raycast(
            Vector3::new(0.0, 2.0, 0.0),
            -Vector3::UNIT_Y,
            5.0,
            PhysicsQueryFilter3D::default(),
        )
        .expect("heightfield collider should be raycastable");
    assert_eq!(hit.entity, entity);
}

#[test]
fn sync_child_collider_keeps_static_trimesh_un_decomposed() {
    let mut backend = RapierBackend3D::new();
    let parent = Entity::new(5, 1);
    let child = Entity::new(6, 1);
    let config = default_config();
    let rb = Rigidbody3D::default().with_body_type(BodyType::Static);
    backend.sync_entity(parent, &rb, &make_transform(Vector3::ZERO), None, &config);

    let trimesh = Collider3D::default().with_shape(ColliderShape3D::Mesh {
        vertices: vec![
            Vector3::new(-1.0, -1.0, 5.0),
            Vector3::new(1.0, -1.0, 5.0),
            Vector3::new(0.0, 1.0, 5.0),
            Vector3::new(0.0, 0.0, 7.0),
        ],
        indices: vec![[0, 1, 2], [0, 3, 1], [1, 3, 2], [2, 3, 0]],
    });
    backend.sync_child_collider(child, parent, &trimesh, None);
    backend.step(&config);

    let ch = backend.lookup_collider(child).expect("child trimesh collider");
    assert!(
        backend
            .core
            .collider_set
            .get(ch)
            .unwrap()
            .shape()
            .as_trimesh()
            .is_some(),
        "static parent child TriMesh must stay a TriMesh rather than convex decomposition"
    );

    let backface_filtered = backend.raycast(
        Vector3::ZERO,
        Vector3::UNIT_Z,
        10.0,
        PhysicsQueryFilter3D {
            hit_backfaces: false,
            ..PhysicsQueryFilter3D::default()
        },
    );
    assert!(
        backface_filtered.is_none(),
        "static child TriMesh should honor backface filtering"
    );
}

#[test]
fn sync_child_collider_reparents_and_updates_in_place() {
    let mut backend = RapierBackend3D::new();
    let parent_a = Entity::new(7, 1);
    let parent_b = Entity::new(8, 1);
    let child = Entity::new(9, 1);
    let config = PhysicsSettings3D {
        gravity: Vector3::ZERO,
        ..default_config()
    };
    let rb = Rigidbody3D::default().with_body_type(BodyType::Static);
    backend.sync_entity(parent_a, &rb, &make_transform(Vector3::ZERO), None, &config);
    backend.sync_entity(
        parent_b,
        &rb,
        &make_transform(Vector3::new(10.0, 0.0, 0.0)),
        None,
        &config,
    );

    let sphere = sphere_collider(0.5);
    backend.sync_child_collider(child, parent_a, &sphere, None);
    let initial_handle = backend.lookup_collider(child).expect("initial child collider");

    backend.sync_child_collider(child, parent_a, &sphere, Some(Vector3::new(0.0, 1.0, 0.0)));
    assert_eq!(
        backend.lookup_collider(child),
        Some(initial_handle),
        "syncing child collider under the same parent should update in place"
    );

    backend.sync_child_collider(child, parent_b, &sphere, None);
    backend.step(&config);

    let hit_b = backend
        .raycast(
            Vector3::new(10.0, 2.0, 0.0),
            -Vector3::UNIT_Y,
            4.0,
            PhysicsQueryFilter3D::default(),
        )
        .expect("reparented child collider should hit under parent_b");
    assert_eq!(hit_b.entity, child);
    assert!(
        backend
            .raycast(
                Vector3::new(0.0, 2.0, 0.0),
                -Vector3::UNIT_Y,
                4.0,
                PhysicsQueryFilter3D::default()
            )
            .is_none(),
        "reparented child collider must no longer hit under parent_a"
    );
}
