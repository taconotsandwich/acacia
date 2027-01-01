use acacia_app::App;
use acacia_core::engine::ToGlam;
use acacia_core::{Entity, Vector2};
use acacia_ecs::{Transform2D, WorldTransform2D};
use acacia_physics2d::{Collider2D, ColliderShape2D, PhysicsQueryFilter2D, PhysicsWorlds2D, WorldId2D};
use rapier2d::prelude::RigidBodyHandle;

use crate::{PhysicsPlugin2D, RapierBackend2D};

fn make_app() -> App {
    let mut app = App::new();
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(PhysicsPlugin2D);
    app.world.register_component::<Transform2D>("Transform2D");
    app.world.register_component::<WorldTransform2D>("WorldTransform2D");
    app
}

fn thin_box() -> Collider2D {
    Collider2D::default()
        .with_shape(ColliderShape2D::box_shape(Vector2::new(0.5, 0.1)))
        .unwrap()
}

fn local_transform(position: Vector2) -> Transform2D {
    Transform2D::identity().with_local_position(position)
}

fn global_transform(position: Vector2) -> WorldTransform2D {
    acacia_ecs::engine::world_transform_2d(position.to_glam(), 0.0, Vector2::ONE.to_glam())
}

fn assert_downward_raycast_hits(app: &App, entity: Entity, x: f32) {
    let hit = app
        .world
        .resource::<PhysicsWorlds2D>()
        .get(WorldId2D(0))
        .expect("default physics world")
        .raycast(
            Vector2::new(x, 1.0),
            -Vector2::UNIT_Y,
            2.0,
            PhysicsQueryFilter2D::default(),
        )
        .expect("bare static collider should be raycastable in the default world");
    assert_eq!(hit.entity, entity);
    assert!(
        (hit.point.y - 0.1).abs() < 1e-4,
        "expected box top at y=0.1, got {}",
        hit.point.y
    );
}

fn body_handle(app: &App, entity: Entity) -> RigidBodyHandle {
    app.world
        .resource::<PhysicsWorlds2D>()
        .get(WorldId2D(0))
        .expect("default physics world")
        .backend_as_any()
        .downcast_ref::<RapierBackend2D>()
        .expect("rapier backend")
        .lookup_body(entity)
        .expect("bare collider should own a fixed body")
}

#[test]
fn parentless_bare_collider_is_static_in_default_world_across_cleanup_ticks() {
    let mut app = make_app();
    let collider = app.world.spawn();
    app.world.insert(collider, thin_box());
    app.world.insert(collider, global_transform(Vector2::new(-2.0, 0.0)));

    app.update();

    assert_downward_raycast_hits(&app, collider, -2.0);
    let first_handle = body_handle(&app, collider);

    for _ in 0..5 {
        app.update();
    }

    assert_downward_raycast_hits(&app, collider, -2.0);
    assert_eq!(
        body_handle(&app, collider),
        first_handle,
        "cleanup should preserve the original fixed body"
    );
}

#[test]
fn bare_collider_under_transform_only_ancestors_is_static_across_cleanup_ticks() {
    let mut app = make_app();

    let root = app.world.spawn();
    app.world.insert(root, local_transform(Vector2::new(3.0, 0.0)));
    app.world.insert(root, global_transform(Vector2::new(3.0, 0.0)));

    let middle = app.world.spawn();
    app.world.insert(middle, local_transform(Vector2::new(1.0, 0.0)));
    app.world.insert(middle, global_transform(Vector2::new(4.0, 0.0)));
    app.world.set_parent(middle, root);

    let collider = app.world.spawn();
    app.world.insert(collider, thin_box());
    app.world.insert(collider, local_transform(Vector2::new(1.0, 0.0)));
    app.world.insert(collider, global_transform(Vector2::new(5.0, 0.0)));
    app.world.set_parent(collider, middle);

    app.update();

    assert_downward_raycast_hits(&app, collider, 5.0);
    let first_handle = body_handle(&app, collider);
    {
        let worlds = app.world.resource::<PhysicsWorlds2D>();
        let default_world = worlds.get(WorldId2D(0)).expect("default physics world");
        assert!(!default_world.has_body(root));
        assert!(!default_world.has_body(middle));
    }

    for _ in 0..5 {
        app.update();
    }

    assert_downward_raycast_hits(&app, collider, 5.0);
    assert_eq!(
        body_handle(&app, collider),
        first_handle,
        "cleanup should preserve the original fixed body"
    );
}
