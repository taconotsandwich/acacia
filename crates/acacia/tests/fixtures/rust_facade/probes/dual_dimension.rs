use acacia::app::App;
use acacia::ecs::{WorldTransform2D, WorldTransform3D, Transform2D, Transform3D};
use acacia::mathematics::{Quat, Vec2, Vec3};
use acacia::physics3d::{Collider3D, PhysicsPlugin3D, PhysicsWorld3D, Rigidbody3D};
use acacia::physics2d::{
    Collider2D, PhysicsPlugin2D, PhysicsWorlds2D, Rigidbody2D, WorldId2D,
};

fn main() {
    let mut app = App::new();
    app.add_plugin(PhysicsPlugin3D);
    app.add_plugin(PhysicsPlugin2D);
    app.world
        .register_component::<Transform2D>("Transform2D");
    app.world
        .register_component::<WorldTransform2D>("WorldTransform2D");

    let body_3d = app.world.spawn();
    app.world.insert(body_3d, Rigidbody3D::default());
    app.world.insert(body_3d, Collider3D::sphere(0.5));
    app.world.insert(
        body_3d,
        Transform3D {
            position: Vec3::new(0.0, 10.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    app.world.insert(
        body_3d,
        WorldTransform3D {
            position: Vec3::new(0.0, 10.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );

    let body_2d = app.world.spawn();
    app.world.insert(body_2d, Rigidbody2D::default());
    app.world.insert(body_2d, Collider2D::circle(0.5));
    app.world.insert(
        body_2d,
        Transform2D {
            position: Vec2::new(0.0, 10.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    app.world.insert(
        body_2d,
        WorldTransform2D {
            position: Vec2::new(0.0, 10.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    for _ in 0..60 {
        app.update();
    }

    let y_3d = app
        .world
        .get_component::<WorldTransform3D>(body_3d)
        .expect("3D body retains its 3D transform")
        .position
        .y;
    let y_2d = app
        .world
        .get_component::<WorldTransform2D>(body_2d)
        .expect("2D body retains its 2D transform")
        .position
        .y;
    let cross_2d_has_3d = app
        .world
        .resource::<PhysicsWorlds2D>()
        .get(WorldId2D::default())
        .expect("the default 2D physics world exists")
        .has_body(body_3d);
    let cross_3d_has_2d = app.world.resource::<PhysicsWorld3D>().has_body(body_2d);

    println!(
        "y2d={y_2d};y3d={y_3d};cross2d3d={cross_2d_has_3d};cross3d2d={cross_3d_has_2d}"
    );
}
