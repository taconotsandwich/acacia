//! Physics event publishing: `PhysicsWorld3D` buffers -> ECS event streams.

use acacia_physics3d::TriggerEvent3D;

use super::*;

/// Drop a dynamic sphere onto a static floor in `app`. Returns (app, ball, floor).
fn make_ball_on_floor(mut app: App, initial_y: f32) -> (App, acacia_core::Entity, acacia_core::Entity) {
    let floor = app.world.spawn();
    app.world
        .insert(floor, Rigidbody3D::default().with_body_type(BodyType::Static));
    app.world.insert(floor, box_collider(Vector3::new(10.0, 0.5, 10.0)));
    app.world.insert(floor, make_transform(Vector3::ZERO));
    app.world.insert(floor, make_global_transform(Vector3::ZERO));

    let ball = app.world.spawn();
    app.world.insert(ball, Rigidbody3D::default());
    app.world.insert(ball, sphere_collider(0.5));
    app.world
        .insert(ball, make_transform(Vector3::new(0.0, initial_y, 0.0)));
    app.world
        .insert(ball, make_global_transform(Vector3::new(0.0, initial_y, 0.0)));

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
    let (mut app, ball, floor) = make_ball_on_floor(make_app(), 3.0);

    let mut enter = None;
    for _ in 0..300 {
        app.update();
        enter = app.world.read_events::<CollisionEvent3D>().and_then(|events| {
            events
                .iter()
                .find(|ev| {
                    ev.phase == PhysicsEventPhase::Enter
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
        !enter.contacts().is_empty(),
        "published Enter must carry its contact points"
    );
}

#[test]
fn collision_enter_reports_how_fast_the_bodies_met() {
    let (mut app, ball, floor) = make_ball_on_floor(ticking_app(), 3.0);

    let mut velocities = Vec::new();
    let mut enter = None;
    for _ in 0..300 {
        velocities.push(
            app.world
                .get_resource::<PhysicsWorld3D>()
                .and_then(|physics| physics.linear_velocity(ball))
                .unwrap_or(Vector3::ZERO),
        );
        app.update();
        enter = app.world.read_events::<CollisionEvent3D>().and_then(|events| {
            events
                .iter()
                .find(|ev| {
                    ev.phase == PhysicsEventPhase::Enter
                        && [ev.entity_a, ev.entity_b].contains(&ball)
                        && [ev.entity_a, ev.entity_b].contains(&floor)
                })
                .cloned()
        });
        if enter.is_some() {
            break;
        }
    }

    let enter = enter.expect("the ball must land on the floor");
    let landing = velocities
        .windows(2)
        .position(|pair| pair[1].y > pair[0].y)
        .expect("the floor must stop the ball");
    assert!(
        velocities[landing].y < -1.0,
        "the ball must be falling as it lands, at {}",
        velocities[landing]
    );
    let ball_seen_from_floor = if enter.entity_a == floor {
        enter.relative_velocity
    } else {
        -enter.relative_velocity
    };
    assert_eq!(
        ball_seen_from_floor, velocities[landing],
        "the floor is still, so the ball moves relative to it at the velocity it had as the landing step began"
    );
}

#[test]
fn trigger_enter_reaches_the_ecs_event_stream() {
    let mut app = make_app();

    let sensor = app.world.spawn();
    app.world
        .insert(sensor, Rigidbody3D::default().with_body_type(BodyType::Static));
    app.world.insert(sensor, sphere_collider(2.0).with_is_trigger(true));
    app.world.insert(sensor, make_transform(Vector3::ZERO));
    app.world.insert(sensor, make_global_transform(Vector3::ZERO));

    let mover = app.world.spawn();
    app.world
        .insert(mover, Rigidbody3D::default().with_gravity_scale(0.0).unwrap());
    app.world.insert(mover, sphere_collider(0.5));
    app.world.insert(mover, make_transform(Vector3::new(0.5, 0.0, 0.0)));
    app.world
        .insert(mover, make_global_transform(Vector3::new(0.5, 0.0, 0.0)));

    let mut entered = false;
    for _ in 0..30 {
        app.update();
        entered = app.world.read_events::<TriggerEvent3D>().is_some_and(|events| {
            events.iter().any(|ev| {
                ev.phase == PhysicsEventPhase::Enter
                    && [ev.entity_a, ev.entity_b].contains(&sensor)
                    && [ev.entity_a, ev.entity_b].contains(&mover)
            })
        });
        if entered {
            break;
        }
    }

    assert!(entered, "trigger Enter must reach EventReader<TriggerEvent3D>");
}

#[test]
fn publishing_leaves_the_physics_world_buffers_empty() {
    let (mut app, _ball, _floor) = make_ball_on_floor(make_app(), 3.0);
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

#[test]
fn contact_normals_point_from_the_first_entity_to_the_second() {
    let (mut app, ball, _) = make_ball_on_floor(ticking_app(), 3.0);
    let mut seen = 0;
    for _ in 0..300 {
        app.update();
        let events = app
            .world
            .read_events::<CollisionEvent3D>()
            .expect("the plugin adds the stream");
        for event in events.iter() {
            let up = if event.entity_b == ball { 1.0 } else { -1.0 };
            for contact in event.contacts() {
                assert!(contact.normal.y * up > 0.9, "{event:?}");
                seen += 1;
            }
        }
    }
    assert!(seen > 0, "the ball must touch the floor");
}
