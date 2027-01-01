//! Integration test verifying `PhysicsPlugin3D` and `PhysicsPlugin2D` can
//! coexist in the same `App` with disjoint archetypes and physics worlds.

use acacia_app::App;
use acacia_core::{Quaternion, Vector2, Vector3};
use acacia_ecs::{Transform2D, Transform3D, WorldTransform2D, WorldTransform3D};
use acacia_physics2d::{Collider2D, ColliderShape2D, PhysicsWorlds2D, Rigidbody2D, WorldId2D};
use acacia_physics2d_rapier::PhysicsPlugin2D;
use acacia_physics3d::{Collider3D, ColliderShape3D, PhysicsWorld3D, Rigidbody3D};
use acacia_physics3d_rapier::PhysicsPlugin3D;

#[test]
fn physics_2d_and_3d_step_independently_in_one_app() {
    let mut app = App::new();
    app.add_plugin(PhysicsPlugin3D);
    app.add_plugin(PhysicsPlugin2D);
    app.world.register_component::<Transform2D>("Transform2D");
    app.world.register_component::<WorldTransform2D>("WorldTransform2D");

    // 3D ball at world (0, 10, 0).
    let e3d = app.world.spawn();
    app.world.insert(e3d, Rigidbody3D::default());
    app.world.insert(
        e3d,
        Collider3D::default().with_shape(ColliderShape3D::Sphere { radius: 0.5 }),
    );
    app.world.insert(
        e3d,
        Transform3D::identity()
            .with_local_position(Vector3::new(0.0, 10.0, 0.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE),
    );
    app.world.insert(
        e3d,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(0.0, 10.0, 0.0))
            .with_local_rotation(Quaternion::IDENTITY)
            .with_local_scale(Vector3::ONE)
            .to_world(),
    );

    // 2D ball at world (0, 10).
    let e2d = app.world.spawn();
    app.world.insert(e2d, Rigidbody2D::default());
    app.world.insert(
        e2d,
        Collider2D::default().with_shape(ColliderShape2D::Circle { radius: 0.5 }),
    );
    app.world.insert(
        e2d,
        Transform2D::identity()
            .with_local_position(Vector2::new(0.0, 10.0))
            .with_local_rotation(0.0)
            .with_local_scale(Vector2::ONE),
    );
    app.world.insert(
        e2d,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(0.0, 10.0))
            .with_local_rotation(0.0)
            .with_local_scale(Vector2::ONE)
            .to_world(),
    );

    for _ in 0..30 {
        app.update();
    }

    let y_3d = app.world.get_component::<WorldTransform3D>(e3d).unwrap().position().y;
    let y_2d = app.world.get_component::<WorldTransform2D>(e2d).unwrap().position().y;

    assert!(y_3d < 10.0, "3D body should have fallen, y was {}", y_3d);
    assert!(y_2d < 10.0, "2D body should have fallen, y was {}", y_2d);
    assert!(
        (y_3d - y_2d).abs() < 0.1,
        "2D and 3D bodies under identical gravity must agree on fall distance: y_3d={}, y_2d={}",
        y_3d,
        y_2d
    );
    let worlds_2d = app.world.resource::<PhysicsWorlds2D>();
    let world_2d = worlds_2d
        .get(WorldId2D::default())
        .expect("the default 2D physics world exists");
    assert!(world_2d.has_body(e2d), "the 2D world simulates the 2D body");
    assert!(!world_2d.has_body(e3d), "the 2D world must not hold the 3D body");
    let world_3d = app.world.resource::<PhysicsWorld3D>();
    assert!(world_3d.has_body(e3d), "the 3D world simulates the 3D body");
    assert!(!world_3d.has_body(e2d), "the 3D world must not hold the 2D body");
}
