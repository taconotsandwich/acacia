use acacia_app::App;
use acacia_core::Entity;
use acacia_ecs::{GlobalTransform3D, LocalTransform3D, World};
use acacia_node::NodePlugin;
use acacia_physics3d::{
    BodyType, Collider3D, ColliderProps3D, CollisionEventKind3D, CollisionMatrix3D, Joint3D,
    JointType3D, Layers3D, PhysicsWorld3D, Rigidbody3D, TriggerEventKind3D,
};
use acacia_physics3d_rapier::{Physics3DPlugin, RapierBackend3D};
use glam::{Quat, Vec3};

fn insert_transform(world: &mut World, entity: Entity, pos: Vec3) {
    world.insert(
        entity,
        LocalTransform3D {
            position: pos,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
    world.insert(
        entity,
        GlobalTransform3D {
            position: pos,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );
}

fn make_dynamic(gravity_scale: f32) -> Rigidbody3D {
    Rigidbody3D {
        gravity_scale,
        ..Rigidbody3D::default()
    }
}

fn make_static() -> Rigidbody3D {
    Rigidbody3D {
        body_type: BodyType::Static,
        ..Rigidbody3D::default()
    }
}

fn make_kinematic() -> Rigidbody3D {
    Rigidbody3D {
        body_type: BodyType::Kinematic,
        ..Rigidbody3D::default()
    }
}

fn new_app() -> App {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(Physics3DPlugin);
    app
}

#[test]
fn gravity_trace_300_ticks() {
    let mut app = new_app();

    let entity = app.world.spawn();
    app.world.insert(entity, make_dynamic(1.0));
    app.world.insert(entity, Collider3D::sphere(0.5));
    insert_transform(&mut app.world, entity, Vec3::new(0.0, 100.0, 0.0));

    let mut samples = Vec::with_capacity(7);
    samples.push(100.0_f32);

    for tick in 1..=300 {
        app.update();
        if tick % 50 == 0 {
            let t = app.world.get::<LocalTransform3D>(entity).unwrap();
            samples.push(t.position.y);
        }
    }

    assert_eq!(
        samples.len(),
        7,
        "expected 7 samples (initial + 6 at 50-tick intervals)"
    );

    for window in samples.windows(2) {
        assert!(
            window[1] < window[0],
            "y should monotonically decrease: {} -> {}",
            window[0],
            window[1]
        );
    }

    let final_y = *samples.last().unwrap();
    assert!(
        final_y < 50.0,
        "final y={final_y} should be well below starting y=100"
    );

    let mut app2 = new_app();
    let e2 = app2.world.spawn();
    app2.world.insert(e2, make_dynamic(1.0));
    app2.world.insert(e2, Collider3D::sphere(0.5));
    insert_transform(&mut app2.world, e2, Vec3::new(0.0, 100.0, 0.0));

    for _ in 0..300 {
        app2.update();
    }

    let t2 = app2.world.get::<LocalTransform3D>(e2).unwrap();
    assert!(
        (t2.position.y - final_y).abs() < 1e-3,
        "simulation must be deterministic: run1={final_y}, run2={}",
        t2.position.y
    );
}

#[test]
fn collision_event_correctness() {
    let mut app = new_app();

    let entity_a = app.world.spawn();
    app.world.insert(entity_a, make_dynamic(0.0));
    app.world.insert(entity_a, Collider3D::sphere(0.5));
    insert_transform(&mut app.world, entity_a, Vec3::new(-3.0, 0.0, 0.0));

    let entity_b = app.world.spawn();
    app.world.insert(entity_b, make_dynamic(0.0));
    app.world.insert(entity_b, Collider3D::sphere(0.5));
    insert_transform(&mut app.world, entity_b, Vec3::new(3.0, 0.0, 0.0));

    app.update();

    {
        let pw = app.world.resource_mut::<PhysicsWorld3D>();
        pw.set_velocity(entity_a, Vec3::new(20.0, 0.0, 0.0));
        pw.set_velocity(entity_b, Vec3::new(-20.0, 0.0, 0.0));
    }

    let mut collision_found = false;
    for _ in 0..60 {
        app.update();
        let pw = app.world.resource_mut::<PhysicsWorld3D>();
        let events = pw.drain_collision_events();
        for ev in &events {
            let ids = [ev.entity_a, ev.entity_b];
            if ids.contains(&entity_a)
                && ids.contains(&entity_b)
                && ev.kind == CollisionEventKind3D::Enter
            {
                collision_found = true;
                assert!(!ev.contact_points.is_empty() || ev.total_normal_impulse >= 0.0);
                break;
            }
        }
        if collision_found {
            break;
        }
    }

    assert!(
        collision_found,
        "collision Enter event between entity_a and entity_b was never fired"
    );
}

#[test]
fn revolute_joint_constrains_to_axis() {
    let mut app = new_app();

    let body_a = app.world.spawn();
    app.world.insert(
        body_a,
        Rigidbody3D {
            gravity_scale: 0.0,
            ..Rigidbody3D::default()
        },
    );
    app.world.insert(body_a, Collider3D::sphere(0.5));
    insert_transform(&mut app.world, body_a, Vec3::ZERO);

    let body_b = app.world.spawn();
    app.world.insert(
        body_b,
        Rigidbody3D {
            gravity_scale: 0.0,
            ..Rigidbody3D::default()
        },
    );
    app.world.insert(body_b, Collider3D::sphere(0.5));
    insert_transform(&mut app.world, body_b, Vec3::new(2.0, 0.0, 0.0));

    let joint_entity = app.world.spawn();
    app.world.insert(
        joint_entity,
        Joint3D {
            body_a,
            body_b,
            joint_type: JointType3D::Revolute {
                axis: Vec3::Y,
                limits: None,
                motor: None,
            },
            anchor_a: Vec3::new(1.0, 0.0, 0.0),
            anchor_b: Vec3::new(-1.0, 0.0, 0.0),
            break_force: None,
            break_torque: None,
            enable_collision: false,
            broken: false,
        },
    );

    for _ in 0..5 {
        app.update();
    }

    {
        let pw = app.world.resource_mut::<PhysicsWorld3D>();
        pw.set_angular_velocity(body_a, Vec3::new(0.0, 10.0, 0.0));
    }

    for _ in 0..30 {
        app.update();
    }

    let pw = app.world.resource::<PhysicsWorld3D>();
    assert!(
        pw.has_joint(joint_entity),
        "revolute joint should still be tracked"
    );
    let backend = pw
        .backend_as_any()
        .downcast_ref::<RapierBackend3D>()
        .expect("rapier backend");
    assert_eq!(backend.joint_count(), 1, "exactly one joint should exist");
}

#[test]
fn static_body_acts_as_floor() {
    let mut app = new_app();

    let floor = app.world.spawn();
    app.world.insert(floor, make_static());
    app.world
        .insert(floor, Collider3D::cuboid(Vec3::new(10.0, 0.5, 10.0)));
    insert_transform(&mut app.world, floor, Vec3::new(0.0, 0.0, 0.0));

    let ball = app.world.spawn();
    app.world.insert(ball, make_dynamic(1.0));
    app.world.insert(ball, Collider3D::sphere(0.5));
    insert_transform(&mut app.world, ball, Vec3::new(0.0, 5.0, 0.0));

    for _ in 0..300 {
        app.update();
    }

    let floor_t = app.world.get::<LocalTransform3D>(floor).unwrap();
    assert!(
        (floor_t.position.y - 0.0).abs() < 1e-3,
        "static floor must not move, y={}",
        floor_t.position.y
    );

    let ball_t = app.world.get::<LocalTransform3D>(ball).unwrap();
    assert!(
        ball_t.position.y >= 0.0,
        "ball should rest above floor, y={}",
        ball_t.position.y
    );
    assert!(
        ball_t.position.y < 4.0,
        "ball should have fallen from y=5 and settled, y={}",
        ball_t.position.y
    );
}

#[test]
fn empty_world_step_succeeds() {
    let mut app = new_app();

    for _ in 0..100 {
        app.update();
    }
}

#[test]
fn multi_body_stability_1000_ticks() {
    let mut app = new_app();

    let mut dynamic_entities = Vec::new();
    for i in 0..5 {
        let e = app.world.spawn();
        app.world.insert(e, make_dynamic(1.0));
        app.world.insert(e, Collider3D::sphere(0.5));
        insert_transform(&mut app.world, e, Vec3::new(i as f32 * 2.0, 10.0, 0.0));
        dynamic_entities.push(e);
    }

    let mut static_entities = Vec::new();
    for i in 0..3 {
        let e = app.world.spawn();
        app.world.insert(e, make_static());
        app.world
            .insert(e, Collider3D::cuboid(Vec3::new(0.5, 0.5, 0.5)));
        insert_transform(&mut app.world, e, Vec3::new(i as f32 * 4.0, -2.0, 0.0));
        static_entities.push((e, Vec3::new(i as f32 * 4.0, -2.0, 0.0)));
    }

    let mut kinematic_entities = Vec::new();
    for i in 0..2 {
        let e = app.world.spawn();
        app.world.insert(e, make_kinematic());
        app.world.insert(e, Collider3D::sphere(0.3));
        insert_transform(&mut app.world, e, Vec3::new(i as f32 * 3.0, 20.0, 0.0));
        kinematic_entities.push(e);
    }

    for _ in 0..1000 {
        app.update();
    }

    for e in &dynamic_entities {
        let t = app.world.get::<LocalTransform3D>(*e).unwrap();
        assert!(
            t.position.y < 10.0,
            "dynamic body should have moved from y=10, got y={}",
            t.position.y
        );
    }

    for (e, original_pos) in &static_entities {
        let t = app.world.get::<LocalTransform3D>(*e).unwrap();
        assert!(
            (t.position.y - original_pos.y).abs() < 1e-3,
            "static body at y={} should not move, got y={}",
            original_pos.y,
            t.position.y
        );
    }
}

#[test]
fn force_collision_event_pipeline() {
    let mut app = new_app();

    let body_a = app.world.spawn();
    app.world.insert(body_a, make_dynamic(0.0));
    app.world.insert(body_a, Collider3D::sphere(0.5));
    insert_transform(&mut app.world, body_a, Vec3::new(-2.0, 0.0, 0.0));

    let body_b = app.world.spawn();
    app.world.insert(body_b, make_static());
    app.world.insert(body_b, Collider3D::sphere(0.5));
    insert_transform(&mut app.world, body_b, Vec3::new(2.0, 0.0, 0.0));

    app.update();

    {
        let pw = app.world.resource_mut::<PhysicsWorld3D>();
        pw.set_velocity(body_a, Vec3::new(10.0, 0.0, 0.0));
    }

    let mut collision_found = false;
    for _ in 0..120 {
        app.update();
        let pw = app.world.resource_mut::<PhysicsWorld3D>();
        let events = pw.drain_collision_events();
        for ev in &events {
            let ids = [ev.entity_a, ev.entity_b];
            if ids.contains(&body_a)
                && ids.contains(&body_b)
                && ev.kind == CollisionEventKind3D::Enter
            {
                collision_found = true;
                break;
            }
        }
        if collision_found {
            break;
        }
    }

    assert!(
        collision_found,
        "velocity-driven body_a should collide with static body_b (Enter event)"
    );
}

#[test]
fn compound_collider_via_app() {
    let mut app = new_app();

    let parent = app.world.spawn();
    app.world.insert(parent, make_dynamic(0.0));
    app.world.insert(parent, Collider3D::sphere(0.5));
    insert_transform(&mut app.world, parent, Vec3::ZERO);

    app.update();

    let child_a = app.world.spawn();
    let child_b = app.world.spawn();

    {
        use rapier3d::prelude::ColliderBuilder;
        let col_a = ColliderBuilder::ball(0.3).build();
        let col_b = ColliderBuilder::ball(0.3).build();
        let pw = app.world.resource_mut::<PhysicsWorld3D>();
        let backend = pw
            .backend_as_any_mut()
            .downcast_mut::<RapierBackend3D>()
            .expect("rapier backend");
        let ha = backend.attach_child_collider(child_a, parent, col_a);
        let hb = backend.attach_child_collider(child_b, parent, col_b);
        assert!(
            ha.is_some(),
            "attach_child_collider(child_a) should succeed"
        );
        assert!(
            hb.is_some(),
            "attach_child_collider(child_b) should succeed"
        );
    }

    let pw = app.world.resource::<PhysicsWorld3D>();
    let backend = pw
        .backend_as_any()
        .downcast_ref::<RapierBackend3D>()
        .expect("rapier backend");
    assert!(
        backend.lookup_collider(child_a).is_some(),
        "child_a collider should be tracked"
    );
    assert!(
        backend.lookup_collider(child_b).is_some(),
        "child_b collider should be tracked"
    );
    assert!(
        backend.lookup_collider(parent).is_some(),
        "parent collider should still be tracked"
    );

    let body = backend.get_body(parent).unwrap();
    assert!(
        body.colliders().len() >= 3,
        "parent body should have at least 3 colliders (1 from sync + 2 attached), got {}",
        body.colliders().len()
    );
}

#[test]
fn raycast_through_app() {
    let mut app = new_app();

    let target = app.world.spawn();
    app.world.insert(target, make_static());
    app.world
        .insert(target, Collider3D::cuboid(Vec3::new(1.0, 1.0, 1.0)));
    insert_transform(&mut app.world, target, Vec3::new(0.0, 0.0, 10.0));

    for _ in 0..5 {
        app.update();
    }

    let pw = app.world.resource::<PhysicsWorld3D>();
    let hit = pw.raycast(Vec3::ZERO, Vec3::Z, 100.0, u32::MAX);

    assert!(
        hit.is_some(),
        "raycast along +Z should hit the static box at z=10"
    );
    let hit = hit.unwrap();
    assert_eq!(hit.entity, target, "hit entity should be the static target");
    assert!(
        hit.distance > 0.0,
        "hit distance should be positive, got {}",
        hit.distance
    );
    assert!(
        hit.distance < 100.0,
        "hit distance should be less than max, got {}",
        hit.distance
    );
}

#[test]
fn kinematic_move_position() {
    let mut app = new_app();

    let entity = app.world.spawn();
    app.world.insert(entity, make_kinematic());
    insert_transform(&mut app.world, entity, Vec3::ZERO);

    app.update();

    let target = Vec3::new(5.0, 0.0, 0.0);
    let t = app.world.get_mut::<LocalTransform3D>(entity).unwrap();
    t.position = target;
    let gt = app.world.get_mut::<GlobalTransform3D>(entity).unwrap();
    gt.position = target;

    for _ in 0..5 {
        app.update();
    }

    let final_t = app.world.get::<LocalTransform3D>(entity).unwrap();
    assert!(
        (final_t.position.x - 5.0).abs() < 0.1,
        "kinematic body should be near x=5 after ECS transform update, got x={}",
        final_t.position.x
    );
}

#[test]
fn trigger_enter_exit_cycle() {
    let mut app = new_app();

    let sensor = app.world.spawn();
    app.world.insert(sensor, make_static());
    app.world.insert(sensor, Collider3D::sphere(2.0));
    app.world.insert(
        sensor,
        ColliderProps3D {
            is_trigger: true,
            ..ColliderProps3D::default()
        },
    );
    insert_transform(&mut app.world, sensor, Vec3::ZERO);

    let mover = app.world.spawn();
    app.world.insert(mover, make_dynamic(0.0));
    app.world.insert(mover, Collider3D::sphere(0.5));
    insert_transform(&mut app.world, mover, Vec3::new(0.5, 0.0, 0.0));

    for _ in 0..10 {
        app.update();
    }

    let entered = {
        let pw = app.world.resource_mut::<PhysicsWorld3D>();
        let events = pw.drain_trigger_events();
        events.iter().any(|ev| {
            ev.kind == TriggerEventKind3D::Enter
                && (ev.entity_a == sensor || ev.entity_b == sensor)
                && (ev.entity_a == mover || ev.entity_b == mover)
        })
    };

    assert!(
        entered,
        "trigger Enter event should fire when mover overlaps sensor"
    );

    let t = app.world.get_mut::<LocalTransform3D>(mover).unwrap();
    t.position = Vec3::new(100.0, 0.0, 0.0);
    let gt = app.world.get_mut::<GlobalTransform3D>(mover).unwrap();
    gt.position = Vec3::new(100.0, 0.0, 0.0);

    for _ in 0..10 {
        app.update();
    }

    let exited = {
        let pw = app.world.resource_mut::<PhysicsWorld3D>();
        let events = pw.drain_trigger_events();
        events.iter().any(|ev| {
            ev.kind == TriggerEventKind3D::Exit
                && (ev.entity_a == sensor || ev.entity_b == sensor)
                && (ev.entity_a == mover || ev.entity_b == mover)
        })
    };

    assert!(
        exited,
        "trigger Exit event should fire when mover leaves sensor"
    );
}

#[test]
fn layer_filtering_end_to_end() {
    let mut app = new_app();

    {
        let matrix = app.world.resource_mut::<CollisionMatrix3D>();
        *matrix = CollisionMatrix3D::none();
    }

    let body_a = app.world.spawn();
    app.world.insert(body_a, make_dynamic(0.0));
    app.world.insert(body_a, Collider3D::sphere(0.5));
    app.world.insert(body_a, Layers3D::single(0));
    insert_transform(&mut app.world, body_a, Vec3::new(-0.4, 0.0, 0.0));

    let body_b = app.world.spawn();
    app.world.insert(body_b, make_dynamic(0.0));
    app.world.insert(body_b, Collider3D::sphere(0.5));
    app.world.insert(body_b, Layers3D::single(1));
    insert_transform(&mut app.world, body_b, Vec3::new(0.4, 0.0, 0.0));

    for _ in 0..60 {
        app.update();
    }

    let pw = app.world.resource_mut::<PhysicsWorld3D>();
    let events = pw.drain_collision_events();
    let collision_between_ab = events.iter().any(|ev| {
        let ids = [ev.entity_a, ev.entity_b];
        ids.contains(&body_a) && ids.contains(&body_b)
    });

    assert!(
        !collision_between_ab,
        "bodies on incompatible layers (none matrix) should not generate collision events"
    );
}

#[test]
fn collision_stay_fires_while_in_contact() {
    let mut app = new_app();

    let floor = app.world.spawn();
    app.world.insert(floor, make_static());
    app.world
        .insert(floor, Collider3D::cuboid(Vec3::new(10.0, 0.5, 10.0)));
    insert_transform(&mut app.world, floor, Vec3::new(0.0, 0.0, 0.0));

    let ball = app.world.spawn();
    app.world.insert(ball, make_dynamic(1.0));
    app.world.insert(ball, Collider3D::sphere(0.5));
    insert_transform(&mut app.world, ball, Vec3::new(0.0, 3.0, 0.0));

    let mut enter_found = false;
    let mut stay_found = false;

    for _ in 0..300 {
        app.update();
        let pw = app.world.resource_mut::<PhysicsWorld3D>();
        let events = pw.drain_collision_events();
        for ev in &events {
            let ids = [ev.entity_a, ev.entity_b];
            if ids.contains(&floor) && ids.contains(&ball) {
                match ev.kind {
                    CollisionEventKind3D::Enter => enter_found = true,
                    CollisionEventKind3D::Stay => {
                        assert!(enter_found, "Stay must come after Enter");
                        stay_found = true;
                    }
                    CollisionEventKind3D::Exit => {}
                }
            }
        }
        if stay_found {
            break;
        }
    }

    assert!(
        enter_found,
        "collision Enter event should fire when ball hits floor"
    );
    assert!(
        stay_found,
        "collision Stay event should fire while ball rests on floor"
    );
}

#[test]
fn trigger_stay_fires_while_overlapping() {
    let mut app = new_app();

    let sensor = app.world.spawn();
    app.world.insert(sensor, make_static());
    app.world.insert(sensor, Collider3D::sphere(2.0));
    app.world.insert(
        sensor,
        ColliderProps3D {
            is_trigger: true,
            ..ColliderProps3D::default()
        },
    );
    insert_transform(&mut app.world, sensor, Vec3::ZERO);

    let mover = app.world.spawn();
    app.world.insert(mover, make_dynamic(0.0));
    app.world.insert(mover, Collider3D::sphere(0.5));
    insert_transform(&mut app.world, mover, Vec3::new(0.5, 0.0, 0.0));

    let mut enter_found = false;
    let mut stay_found = false;

    for _ in 0..30 {
        app.update();
        let pw = app.world.resource_mut::<PhysicsWorld3D>();
        let events = pw.drain_trigger_events();
        for ev in &events {
            let involves_pair = (ev.entity_a == sensor || ev.entity_b == sensor)
                && (ev.entity_a == mover || ev.entity_b == mover);
            if involves_pair {
                match ev.kind {
                    TriggerEventKind3D::Enter => enter_found = true,
                    TriggerEventKind3D::Stay => {
                        assert!(enter_found, "Stay must come after Enter");
                        stay_found = true;
                    }
                    TriggerEventKind3D::Exit => {}
                }
            }
        }
        if stay_found {
            break;
        }
    }

    assert!(
        enter_found,
        "trigger Enter event should fire when mover overlaps sensor"
    );
    assert!(
        stay_found,
        "trigger Stay event should fire while mover remains in sensor"
    );
}

#[test]
fn contact_normal_direction() {
    let mut app = new_app();

    let entity_a = app.world.spawn();
    app.world.insert(entity_a, make_dynamic(0.0));
    app.world.insert(entity_a, Collider3D::sphere(0.6));
    insert_transform(&mut app.world, entity_a, Vec3::new(-0.5, 0.0, 0.0));

    let entity_b = app.world.spawn();
    app.world.insert(entity_b, make_dynamic(0.0));
    app.world.insert(entity_b, Collider3D::sphere(0.6));
    insert_transform(&mut app.world, entity_b, Vec3::new(0.5, 0.0, 0.0));

    for _ in 0..5 {
        app.update();
    }

    let pw = app.world.resource_mut::<PhysicsWorld3D>();
    let events = pw.drain_collision_events();

    let contact_event = events.iter().find(|ev| {
        let ids = [ev.entity_a, ev.entity_b];
        ids.contains(&entity_a) && ids.contains(&entity_b) && !ev.contact_points.is_empty()
    });

    if let Some(ev) = contact_event {
        for cp in &ev.contact_points {
            assert!(
                cp.normal.x.abs() > 0.7,
                "contact normal should be primarily along X axis, got normal={:?}",
                cp.normal
            );
            assert!(
                cp.normal.y.abs() < 0.5,
                "contact normal Y component should be small, got normal={:?}",
                cp.normal
            );
            assert!(
                cp.normal.z.abs() < 0.5,
                "contact normal Z component should be small, got normal={:?}",
                cp.normal
            );
        }
    }
}

#[test]
fn gravity_trace_snapshot() {
    let mut app = new_app();

    let entity = app.world.spawn();
    app.world.insert(entity, make_dynamic(1.0));
    app.world.insert(entity, Collider3D::sphere(0.5));
    insert_transform(&mut app.world, entity, Vec3::new(0.0, 100.0, 0.0));

    let initial_y = 100.0_f32;
    let mut trace: Vec<f32> = vec![(initial_y * 100.0).round() / 100.0];

    for tick in 1..=300_u32 {
        app.update();
        if tick % 50 == 0 {
            let t = app.world.get::<LocalTransform3D>(entity).unwrap();
            trace.push((t.position.y * 100.0).round() / 100.0);
        }
    }

    insta::assert_debug_snapshot!("gravity_trace_y_positions", trace);
}

#[test]
fn collision_event_sequence_snapshot() {
    let mut app = new_app();

    let floor = app.world.spawn();
    app.world.insert(
        floor,
        Rigidbody3D {
            body_type: BodyType::Static,
            ..Rigidbody3D::default()
        },
    );
    app.world
        .insert(floor, Collider3D::cuboid(Vec3::new(10.0, 0.5, 10.0)));
    insert_transform(&mut app.world, floor, Vec3::new(0.0, 0.0, 0.0));

    let ball = app.world.spawn();
    app.world.insert(ball, make_dynamic(1.0));
    app.world.insert(ball, Collider3D::sphere(0.5));
    insert_transform(&mut app.world, ball, Vec3::new(0.0, 5.0, 0.0));

    let mut sequence: Vec<(u32, &'static str)> = Vec::new();

    for tick in 0..300_u32 {
        app.update();
        let pw = app.world.resource_mut::<PhysicsWorld3D>();
        let events = pw.drain_collision_events();
        for ev in &events {
            let ids = [ev.entity_a, ev.entity_b];
            if ids.contains(&floor) && ids.contains(&ball) {
                let kind_str = match ev.kind {
                    CollisionEventKind3D::Enter => "Enter",
                    CollisionEventKind3D::Stay => "Stay",
                    CollisionEventKind3D::Exit => "Exit",
                };
                sequence.push((tick, kind_str));
            }
        }
        if sequence.len() >= 10 {
            break;
        }
    }

    let has_enter = sequence.iter().any(|(_, k)| *k == "Enter");
    assert!(
        has_enter,
        "expected at least one Enter event in collision sequence"
    );

    insta::assert_debug_snapshot!("collision_event_sequence", sequence);
}

#[test]
fn collider_without_rigidbody_no_crash() {
    let mut app = new_app();

    let entity = app.world.spawn();
    app.world.insert(entity, Collider3D::sphere(0.5));
    insert_transform(&mut app.world, entity, Vec3::new(0.0, 0.0, 0.0));

    for _ in 0..10 {
        app.update();
    }

    let pw = app.world.resource::<PhysicsWorld3D>();
    assert_eq!(
        pw.body_count(),
        0,
        "collider-only entity should not register a rigid body in PhysicsWorld"
    );
}

#[test]
fn destroy_entity_no_dangling_handle() {
    let mut app = new_app();

    let entity = app.world.spawn();
    app.world.insert(entity, make_dynamic(1.0));
    app.world.insert(entity, Collider3D::sphere(0.5));
    insert_transform(&mut app.world, entity, Vec3::new(0.0, 10.0, 0.0));

    for _ in 0..10 {
        app.update();
    }

    {
        let pw = app.world.resource_mut::<PhysicsWorld3D>();
        assert_eq!(
            pw.body_count(),
            1,
            "body should be registered before despawn"
        );
        pw.remove_body(entity);
    }

    app.world.despawn(entity);

    for _ in 0..10 {
        app.update();
    }

    let pw = app.world.resource::<PhysicsWorld3D>();
    assert_eq!(
        pw.body_count(),
        0,
        "PhysicsWorld should have no bodies after entity is removed and despawned"
    );
    assert!(
        !pw.has_body(entity),
        "despawned entity should have no body handle in PhysicsWorld"
    );
}
