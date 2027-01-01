use acacia_app::App;
use acacia_core::engine::ToGlam;
use acacia_core::{BodyType, Quaternion, Vector3};
use acacia_ecs::{Transform3D, WorldTransform3D};
use acacia_physics3d::queries::PhysicsQueryFilter3D;
use acacia_physics3d::{Collider3D, ColliderShape3D, PhysicsWorld3D, Rigidbody3D};

use crate::{PhysicsPlugin3D, RapierBackend3D};

fn make_app() -> App {
    let mut app = App::new();
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(PhysicsPlugin3D);
    app
}

fn local_transform(position: Vector3) -> Transform3D {
    Transform3D::identity().with_local_position(position)
}

fn global_transform(position: Vector3) -> WorldTransform3D {
    acacia_ecs::engine::world_transform_3d(
        position.to_glam(),
        Quaternion::IDENTITY.to_glam(),
        Vector3::ONE.to_glam(),
    )
}

fn box_collider(half_extents: Vector3) -> Collider3D {
    Collider3D::default()
        .with_shape(ColliderShape3D::box_shape(half_extents))
        .unwrap()
}

#[test]
fn bare_static_box_remains_raycastable_across_cleanup_ticks() {
    let mut app = make_app();
    let floor = app.world.spawn();
    app.world.insert(floor, box_collider(Vector3::new(4.0, 0.1, 4.0)));
    app.world.insert(floor, global_transform(Vector3::new(0.0, -0.1, 0.0)));

    app.update();

    let first_hit = app
        .world
        .resource::<PhysicsWorld3D>()
        .raycast(
            Vector3::new(2.5, 1.0, 0.0),
            -Vector3::UNIT_Y,
            2.0,
            PhysicsQueryFilter3D::default(),
        )
        .expect("bare static floor should be raycastable after one fixed tick");
    assert_eq!(first_hit.entity, floor);
    assert!(
        first_hit.point.y.abs() < 1e-4,
        "floor surface should be at y=0, got {}",
        first_hit.point.y
    );

    let first_body_handle = {
        let physics_world = app.world.resource::<PhysicsWorld3D>();
        physics_world
            .backend_as_any()
            .downcast_ref::<RapierBackend3D>()
            .expect("rapier backend")
            .lookup_body(floor)
            .expect("bare collider should own a fixed body")
    };

    for _ in 0..5 {
        app.update();
    }

    let persistent_hit = app
        .world
        .resource::<PhysicsWorld3D>()
        .raycast(
            Vector3::new(2.5, 1.0, 0.0),
            -Vector3::UNIT_Y,
            2.0,
            PhysicsQueryFilter3D::default(),
        )
        .expect("cleanup must not reap the bare collider body");
    assert_eq!(persistent_hit.entity, floor);
    assert!(persistent_hit.point.y.abs() < 1e-4);

    let persistent_body_handle = {
        let physics_world = app.world.resource::<PhysicsWorld3D>();
        physics_world
            .backend_as_any()
            .downcast_ref::<RapierBackend3D>()
            .expect("rapier backend")
            .lookup_body(floor)
            .expect("bare collider body should remain tracked")
    };
    assert_eq!(
        persistent_body_handle, first_body_handle,
        "cleanup should preserve the original fixed body rather than recreate it"
    );
}

#[test]
fn grandchild_collider_attaches_at_its_body_relative_world_position() {
    let mut app = make_app();

    let body = app.world.spawn();
    app.world
        .insert(body, Rigidbody3D::default().with_body_type(BodyType::Static));
    app.world.insert(body, local_transform(Vector3::new(10.0, 0.0, 0.0)));
    app.world.insert(body, global_transform(Vector3::new(10.0, 0.0, 0.0)));

    let middle = app.world.spawn();
    app.world.insert(middle, local_transform(Vector3::new(2.0, 0.0, 0.0)));
    app.world.set_parent(middle, body);

    let grandchild = app.world.spawn();
    app.world.insert(grandchild, box_collider(Vector3::splat(0.5)));
    app.world
        .insert(grandchild, local_transform(Vector3::new(3.0, 0.0, 0.0)));
    app.world
        .insert(grandchild, global_transform(Vector3::new(15.0, 0.0, 0.0)));
    app.world.set_parent(grandchild, middle);

    app.update();

    {
        let physics_world = app.world.resource::<PhysicsWorld3D>();
        let backend = physics_world
            .backend_as_any()
            .downcast_ref::<RapierBackend3D>()
            .expect("rapier backend");
        assert!(
            backend.lookup_body(grandchild).is_none(),
            "grandchild collider should not receive a standalone body"
        );
        let collider_handle = backend.lookup_collider(grandchild).expect("grandchild collider");
        assert!(
            backend
                .body(body)
                .expect("root body")
                .colliders()
                .contains(&collider_handle),
            "grandchild collider should be attached to the root body"
        );
    }

    let correct_position_hit = app
        .world
        .resource::<PhysicsWorld3D>()
        .raycast(
            Vector3::new(15.0, 2.0, 0.0),
            -Vector3::UNIT_Y,
            4.0,
            PhysicsQueryFilter3D::default(),
        )
        .expect("grandchild collider should be placed at its world position");
    assert_eq!(correct_position_hit.entity, grandchild);
    assert!(
        (correct_position_hit.point.y - 0.5).abs() < 1e-4,
        "expected the box top at y=0.5, got {}",
        correct_position_hit.point.y
    );

    let immediate_local_position_hit = app.world.resource::<PhysicsWorld3D>().raycast(
        Vector3::new(13.0, 2.0, 0.0),
        -Vector3::UNIT_Y,
        4.0,
        PhysicsQueryFilter3D::default(),
    );
    assert!(
        immediate_local_position_hit.is_none(),
        "grandchild local position must not be treated as root-body-relative"
    );

    app.world.insert(
        grandchild,
        Collider3D::default().with_shape(ColliderShape3D::sphere(0.75)).unwrap(),
    );
    app.update();

    let rebuilt_hit = app
        .world
        .resource::<PhysicsWorld3D>()
        .raycast(
            Vector3::new(15.0, 2.0, 0.0),
            -Vector3::UNIT_Y,
            4.0,
            PhysicsQueryFilter3D::default(),
        )
        .expect("rebuilt grandchild collider should retain its body-relative position");
    assert_eq!(rebuilt_hit.entity, grandchild);
    assert!(
        (rebuilt_hit.point.y - 0.75).abs() < 1e-4,
        "expected rebuilt sphere top at y=0.75, got {}",
        rebuilt_hit.point.y
    );
}

#[test]
fn moved_bare_static_collider_updates_its_fixed_body_pose() {
    let mut app = make_app();
    let collider = app.world.spawn();
    app.world.insert(collider, box_collider(Vector3::splat(0.5)));
    app.world.insert(collider, global_transform(Vector3::ZERO));

    for _ in 0..3 {
        app.update();
    }

    let old_position_hit = app
        .world
        .resource::<PhysicsWorld3D>()
        .raycast(
            Vector3::new(0.0, 2.0, 0.0),
            -Vector3::UNIT_Y,
            4.0,
            PhysicsQueryFilter3D::default(),
        )
        .expect("bare collider should initially be raycastable");
    assert_eq!(old_position_hit.entity, collider);

    let moved_rotation = Quaternion::create_from_axis_angle(Vector3::UNIT_Y, std::f32::consts::FRAC_PI_4);
    app.world.insert(
        collider,
        acacia_ecs::engine::world_transform_3d(
            Vector3::new(3.0, 0.0, 0.0).to_glam(),
            moved_rotation.to_glam(),
            Vector3::ONE.to_glam(),
        ),
    );
    app.update();

    let new_position_hit = app
        .world
        .resource::<PhysicsWorld3D>()
        .raycast(
            Vector3::new(3.0, 2.0, 0.0),
            -Vector3::UNIT_Y,
            4.0,
            PhysicsQueryFilter3D::default(),
        )
        .expect("moved bare collider should be raycastable at its new position");
    assert_eq!(new_position_hit.entity, collider);
    assert!(
        (new_position_hit.point.y - 0.5).abs() < 1e-4,
        "expected the moved box top at y=0.5, got {}",
        new_position_hit.point.y
    );

    let stale_position_hit = app.world.resource::<PhysicsWorld3D>().raycast(
        Vector3::new(0.0, 2.0, 0.0),
        -Vector3::UNIT_Y,
        4.0,
        PhysicsQueryFilter3D::default(),
    );
    assert!(
        stale_position_hit.is_none(),
        "moved bare collider should no longer be raycastable at its old position"
    );

    let (_, body_rotation) = app
        .world
        .resource::<PhysicsWorld3D>()
        .body_pose(collider)
        .expect("bare collider should retain its fixed body");
    assert!(
        body_rotation.dot(moved_rotation).abs() > 1.0 - 1e-5,
        "fixed body should follow the bare collider rotation"
    );
}
