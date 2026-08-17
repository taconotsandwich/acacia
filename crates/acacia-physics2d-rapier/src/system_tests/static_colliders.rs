use acacia_app::App;
use acacia_core::Entity;
use acacia_ecs::{GlobalTransform2D, LocalTransform2D};
use acacia_physics2d::{AppQueriesExt2D, Collider2D, PhysicsQuery2D, PhysicsWorlds2D, WorldId2D};
use glam::Vec2;
use rapier2d::prelude::RigidBodyHandle;

use crate::{PhysicsPlugin2D, RapierBackend2D};

fn make_app() -> App {
    let mut app = App::new();
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(PhysicsPlugin2D);
    app.world
        .register_component::<LocalTransform2D>("LocalTransform2D");
    app.world
        .register_component::<GlobalTransform2D>("GlobalTransform2D");
    app
}

fn local_transform(position: Vec2) -> LocalTransform2D {
    LocalTransform2D {
        position,
        rotation: 0.0,
        scale: Vec2::ONE,
    }
}

fn global_transform(position: Vec2) -> GlobalTransform2D {
    GlobalTransform2D {
        position,
        rotation: 0.0,
        scale: Vec2::ONE,
    }
}

fn assert_downward_raycast_hits(app: &App, entity: Entity, x: f32) {
    let hit = app
        .physics2d_raycast(
            WorldId2D(0),
            Vec2::new(x, 1.0),
            Vec2::NEG_Y,
            2.0,
            PhysicsQuery2D::default(),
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
    app.world
        .insert(collider, Collider2D::rect(Vec2::new(0.5, 0.1)));
    app.world
        .insert(collider, global_transform(Vec2::new(-2.0, 0.0)));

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
    app.world.insert(root, local_transform(Vec2::new(3.0, 0.0)));
    app.world
        .insert(root, global_transform(Vec2::new(3.0, 0.0)));

    let middle = app.world.spawn();
    app.world
        .insert(middle, local_transform(Vec2::new(1.0, 0.0)));
    app.world
        .insert(middle, global_transform(Vec2::new(4.0, 0.0)));
    app.world.set_parent(middle, root);

    let collider = app.world.spawn();
    app.world
        .insert(collider, Collider2D::rect(Vec2::new(0.5, 0.1)));
    app.world
        .insert(collider, local_transform(Vec2::new(1.0, 0.0)));
    app.world
        .insert(collider, global_transform(Vec2::new(5.0, 0.0)));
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
