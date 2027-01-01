use acacia_app::App;
use acacia_core::engine::ToScript;
use glam::{Quat, Vec3};

use crate::PhysicsPlugin3D;
use acacia_ecs::{Transform3D, WorldTransform3D};
use acacia_physics3d::{Collider3D, ColliderShape3D, PhysicsWorld3D, Rigidbody3D};

fn make_transform(pos: Vec3) -> Transform3D {
    Transform3D::identity().with_local_position(pos.to_script())
}

fn make_global_transform(pos: Vec3) -> WorldTransform3D {
    acacia_ecs::engine::world_transform_3d(pos, Quat::IDENTITY, Vec3::ONE)
}

#[test]
fn physics_cleanup_removes_dead_bodies() {
    let mut app = App::new();
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(PhysicsPlugin3D);

    let entity = app.world.spawn();
    app.world.insert(entity, Rigidbody3D::default());
    app.world.insert(
        entity,
        Collider3D::default().with_shape(ColliderShape3D::Sphere { radius: 0.5 }),
    );
    app.world.insert(entity, make_transform(Vec3::ZERO));
    app.world.insert(entity, make_global_transform(Vec3::ZERO));

    app.update();
    assert_eq!(
        app.world.resource::<PhysicsWorld3D>().body_count(),
        1,
        "body should be tracked after first update"
    );

    app.world.despawn(entity);

    app.update();
    assert_eq!(
        app.world.resource::<PhysicsWorld3D>().body_count(),
        0,
        "cleanup should remove body for despawned entity"
    );
}
