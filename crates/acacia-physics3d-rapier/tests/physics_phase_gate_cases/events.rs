use super::*;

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
fn collider_without_rigidbody_creates_fixed_body() {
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
        1,
        "collider-only entity should register an implicit fixed body"
    );
    let body = pw
        .backend_as_any()
        .downcast_ref::<RapierBackend3D>()
        .expect("rapier backend")
        .get_body(entity)
        .expect("collider-only entity body");
    assert!(body.is_fixed(), "implicit collider body should be fixed");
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
