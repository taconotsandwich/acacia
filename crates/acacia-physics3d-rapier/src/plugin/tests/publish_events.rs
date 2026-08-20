//! Physics event publishing: `PhysicsWorld3D` buffers -> ECS event streams.

use acacia_physics3d::{CollisionEventKind3D, TriggerEvent3D, TriggerEventKind3D};

use super::*;

/// Drop a dynamic sphere onto a static floor. Returns (app, ball, floor).
fn make_ball_on_floor(initial_y: f32) -> (App, acacia_core::Entity, acacia_core::Entity) {
    let mut app = make_app();

    let floor = app.world.spawn();
    app.world.insert(
        floor,
        Rigidbody3D {
            body_type: BodyType3D::Static,
            ..Rigidbody3D::default()
        },
    );
    app.world
        .insert(floor, Collider3D::cuboid(Vec3::new(10.0, 0.5, 10.0)));
    app.world.insert(floor, make_transform(Vec3::ZERO));
    app.world.insert(floor, make_global_transform(Vec3::ZERO));

    let ball = app.world.spawn();
    app.world.insert(ball, Rigidbody3D::default());
    app.world.insert(ball, Collider3D::sphere(0.5));
    app.world
        .insert(ball, make_transform(Vec3::new(0.0, initial_y, 0.0)));
    app.world
        .insert(ball, make_global_transform(Vec3::new(0.0, initial_y, 0.0)));

    (app, ball, floor)
}

#[test]
fn plugin_registers_event_streams() {
    let app = make_app();
    // A registered-but-empty stream reads as `Some([])`; an unregistered one
    // reads as `None`.
    assert!(app.world.read_events::<CollisionEvent3D>().is_some());
    assert!(app.world.read_events::<TriggerEvent3D>().is_some());
}

#[test]
fn collision_enter_reaches_the_ecs_event_stream() {
    let (mut app, ball, floor) = make_ball_on_floor(3.0);

    let mut enter = None;
    for _ in 0..300 {
        app.update();
        enter = app
            .world
            .read_events::<CollisionEvent3D>()
            .and_then(|events| {
                events
                    .iter()
                    .find(|ev| {
                        ev.kind == CollisionEventKind3D::Enter
                            && [ev.entity_a, ev.entity_b].contains(&ball)
                            && [ev.entity_a, ev.entity_b].contains(&floor)
                    })
                    .cloned()
            });
        if enter.is_some() {
            break;
        }
    }

    let enter = enter.expect("collision Enter must reach EventReader<CollisionEvent3D>");
    assert!(
        !enter.contact_points.is_empty(),
        "published Enter must carry its contact points"
    );
}

#[test]
fn trigger_enter_reaches_the_ecs_event_stream() {
    let mut app = make_app();

    let sensor = app.world.spawn();
    app.world.insert(
        sensor,
        Rigidbody3D {
            body_type: BodyType3D::Static,
            ..Rigidbody3D::default()
        },
    );
    app.world.insert(sensor, Collider3D::sphere(2.0));
    app.world.insert(
        sensor,
        ColliderProps3D {
            is_trigger: true,
            ..ColliderProps3D::default()
        },
    );
    app.world.insert(sensor, make_transform(Vec3::ZERO));
    app.world.insert(sensor, make_global_transform(Vec3::ZERO));

    let mover = app.world.spawn();
    app.world.insert(
        mover,
        Rigidbody3D {
            gravity_scale: 0.0,
            ..Rigidbody3D::default()
        },
    );
    app.world.insert(mover, Collider3D::sphere(0.5));
    app.world
        .insert(mover, make_transform(Vec3::new(0.5, 0.0, 0.0)));
    app.world
        .insert(mover, make_global_transform(Vec3::new(0.5, 0.0, 0.0)));

    let mut entered = false;
    for _ in 0..30 {
        app.update();
        entered = app
            .world
            .read_events::<TriggerEvent3D>()
            .is_some_and(|events| {
                events.iter().any(|ev| {
                    ev.kind == TriggerEventKind3D::Enter
                        && [ev.entity_a, ev.entity_b].contains(&sensor)
                        && [ev.entity_a, ev.entity_b].contains(&mover)
                })
            });
        if entered {
            break;
        }
    }

    assert!(
        entered,
        "trigger Enter must reach EventReader<TriggerEvent3D>"
    );
}

#[test]
fn publishing_leaves_the_physics_world_buffers_empty() {
    let (mut app, _ball, _floor) = make_ball_on_floor(3.0);
    for _ in 0..120 {
        app.update();
    }

    // Publishing owns the drain, so nothing is left behind to accumulate
    // across ticks.
    let physics_world = app.world.resource_mut::<PhysicsWorld3D>();
    assert!(
        physics_world.collision_events().is_empty(),
        "collision buffer must be empty after publishing"
    );
    assert!(
        physics_world.trigger_events().is_empty(),
        "trigger buffer must be empty after publishing"
    );
}
