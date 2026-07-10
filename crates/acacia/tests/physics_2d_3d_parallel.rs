//! Integration test verifying `Physics3DPlugin` (3D) and `Physics2DPlugin` can
//! coexist in the same `App` with disjoint archetypes. The spec phase-gate at
//! the design notes calls
//! this out as a top-level slice A invariant.

use acacia::app::App;
use acacia::ecs::{GlobalTransform2D, GlobalTransform3D, LocalTransform2D, LocalTransform3D};
use acacia::physics::{Collider3D, Physics3DPlugin, Rigidbody3D};
use acacia::physics2d::{Collider2D, Physics2DPlugin, Rigidbody2D};
use glam::{Quat, Vec2, Vec3};

#[test]
fn physics_2d_and_3d_step_independently_in_one_app() {
    let mut app = App::new();
    app.add_plugin(Physics3DPlugin);
    app.add_plugin(Physics2DPlugin);
    app.world
        .register_component::<LocalTransform2D>("LocalTransform2D");
    app.world
        .register_component::<GlobalTransform2D>("GlobalTransform2D");

    // 3D ball at world (0, 10, 0).
    let e3d = app.world.spawn();
    app.world.insert(e3d, Rigidbody3D::default());
    app.world.insert(e3d, Collider3D::sphere(0.5));
    app.world.insert(
        e3d,
        LocalTransform3D {
            position: Vec3::new(0.0, 10.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    app.world.insert(
        e3d,
        GlobalTransform3D {
            position: Vec3::new(0.0, 10.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );

    // 2D ball at world (0, 10).
    let e2d = app.world.spawn();
    app.world.insert(e2d, Rigidbody2D::default());
    app.world.insert(e2d, Collider2D::circle(0.5));
    app.world.insert(
        e2d,
        LocalTransform2D {
            position: Vec2::new(0.0, 10.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    app.world.insert(
        e2d,
        GlobalTransform2D {
            position: Vec2::new(0.0, 10.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    for _ in 0..30 {
        app.update();
    }

    let y_3d = app
        .world
        .get_component::<GlobalTransform3D>(e3d)
        .unwrap()
        .position
        .y;
    let y_2d = app
        .world
        .get_component::<GlobalTransform2D>(e2d)
        .unwrap()
        .position
        .y;

    assert!(y_3d < 10.0, "3D body should have fallen, y was {}", y_3d);
    assert!(y_2d < 10.0, "2D body should have fallen, y was {}", y_2d);
    assert!(
        (y_3d - y_2d).abs() < 0.1,
        "2D and 3D bodies under identical gravity must agree on fall distance: y_3d={}, y_2d={}",
        y_3d,
        y_2d
    );
}
