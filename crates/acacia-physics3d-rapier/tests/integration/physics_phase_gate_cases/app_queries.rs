use super::*;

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

    let mut entered = false;
    for _ in 0..10 {
        app.update();
        entered |= trigger_events(&app)
            .as_deref()
            .unwrap_or_default()
            .iter()
            .any(|ev| {
                ev.kind == TriggerEventKind3D::Enter
                    && (ev.entity_a == sensor || ev.entity_b == sensor)
                    && (ev.entity_a == mover || ev.entity_b == mover)
            });
    }

    assert!(
        entered,
        "trigger Enter event should fire when mover overlaps sensor"
    );

    let t = app.world.get_mut::<LocalTransform3D>(mover).unwrap();
    t.position = Vec3::new(100.0, 0.0, 0.0);
    let gt = app.world.get_mut::<GlobalTransform3D>(mover).unwrap();
    gt.position = Vec3::new(100.0, 0.0, 0.0);

    let mut exited = false;
    for _ in 0..10 {
        app.update();
        exited |= trigger_events(&app)
            .as_deref()
            .unwrap_or_default()
            .iter()
            .any(|ev| {
                ev.kind == TriggerEventKind3D::Exit
                    && (ev.entity_a == sensor || ev.entity_b == sensor)
                    && (ev.entity_a == mover || ev.entity_b == mover)
            });
    }

    assert!(
        exited,
        "trigger Exit event should fire when mover leaves sensor"
    );
}

#[test]
fn layer_filtering_end_to_end() {
    let mut app = new_app();

    let body_a = app.world.spawn();
    app.world.insert(body_a, make_dynamic(0.0));
    app.world.insert(body_a, Collider3D::sphere(0.5));
    app.world.insert(
        body_a,
        ColliderProps3D {
            filter: acacia_ecs::CollisionFilter {
                membership: 1,
                mask: 0,
            },
            ..Default::default()
        },
    );
    insert_transform(&mut app.world, body_a, Vec3::new(-0.4, 0.0, 0.0));

    let body_b = app.world.spawn();
    app.world.insert(body_b, make_dynamic(0.0));
    app.world.insert(body_b, Collider3D::sphere(0.5));
    app.world.insert(
        body_b,
        ColliderProps3D {
            filter: acacia_ecs::CollisionFilter {
                membership: 2,
                mask: 0,
            },
            ..Default::default()
        },
    );
    insert_transform(&mut app.world, body_b, Vec3::new(0.4, 0.0, 0.0));

    let mut collision_between_ab = false;
    for _ in 0..60 {
        app.update();
        collision_between_ab |= collision_events(&app)
            .as_deref()
            .unwrap_or_default()
            .iter()
            .any(|ev| {
                let ids = [ev.entity_a, ev.entity_b];
                ids.contains(&body_a) && ids.contains(&body_b)
            });
    }

    assert!(
        !collision_between_ab,
        "bodies on a disabled layer pair should not generate collision events"
    );
}
