use super::*;
use acacia_core::Vector3;
use acacia_core::engine::ToGlam;

#[test]
fn compound_collider_via_app() {
    let mut app = new_app();

    let parent = app.world.spawn();
    app.world.insert(parent, make_dynamic(0.0));
    app.world.insert(parent, sphere_collider(0.5));
    insert_transform(&mut app.world, parent, Vector3::ZERO);

    app.update();

    let child_a = app.world.spawn();
    let child_b = app.world.spawn();

    {
        use rapier3d::prelude::ColliderBuilder;
        let col_a = ColliderBuilder::ball(0.3).build();
        let col_b = ColliderBuilder::ball(0.3).build();
        let mut pw = app.world.resource_mut::<PhysicsWorld3D>();
        let backend = pw
            .backend_as_any_mut()
            .downcast_mut::<RapierBackend3D>()
            .expect("rapier backend");
        let ha = backend.attach_child_collider(child_a, parent, col_a);
        let hb = backend.attach_child_collider(child_b, parent, col_b);
        assert!(ha.is_some(), "attach_child_collider(child_a) should succeed");
        assert!(hb.is_some(), "attach_child_collider(child_b) should succeed");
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

    let body = backend.body(parent).unwrap();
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
    app.world.insert(target, box_collider(Vector3::new(1.0, 1.0, 1.0)));
    insert_transform(&mut app.world, target, Vector3::new(0.0, 0.0, 10.0));

    for _ in 0..5 {
        app.update();
    }

    let pw = app.world.resource::<PhysicsWorld3D>();
    let hit = pw.raycast(
        Vector3::ZERO,
        Vector3::UNIT_Z,
        100.0,
        acacia_physics3d::queries::PhysicsQueryFilter3D::default(),
    );

    assert!(hit.is_some(), "raycast along +Z should hit the static box at z=10");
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
    insert_transform(&mut app.world, entity, Vector3::ZERO);

    app.update();

    let target = Vector3::new(5.0, 0.0, 0.0);
    let mut t = app.world.get_mut::<Transform3D>(entity).unwrap();
    t.set_local_position(target);
    let mut gt = app.world.get_mut::<WorldTransform3D>(entity).unwrap();
    *gt = acacia_ecs::engine::world_transform_3d(target.to_glam(), gt.rotation().to_glam(), gt.scale().to_glam());

    for _ in 0..5 {
        app.update();
    }

    let final_t = app.world.get::<Transform3D>(entity).unwrap();
    assert!(
        (final_t.local_position().x - 5.0).abs() < 0.1,
        "kinematic body should be near x=5 after ECS transform update, got x={}",
        final_t.local_position().x
    );
}

#[test]
fn trigger_enter_exit_cycle() {
    let mut app = new_app();

    let sensor = app.world.spawn();
    app.world.insert(sensor, make_static());
    app.world.insert(sensor, sphere_collider(2.0).with_is_trigger(true));
    insert_transform(&mut app.world, sensor, Vector3::ZERO);

    let mover = app.world.spawn();
    app.world.insert(mover, make_dynamic(0.0));
    app.world.insert(mover, sphere_collider(0.5));
    insert_transform(&mut app.world, mover, Vector3::new(0.5, 0.0, 0.0));

    let mut entered = false;
    for _ in 0..10 {
        app.update();
        entered |= trigger_events(&app).as_deref().unwrap_or_default().iter().any(|ev| {
            ev.phase == PhysicsEventPhase::Enter
                && (ev.entity_a == sensor || ev.entity_b == sensor)
                && (ev.entity_a == mover || ev.entity_b == mover)
        });
    }

    assert!(entered, "trigger Enter event should fire when mover overlaps sensor");

    let mut t = app.world.get_mut::<Transform3D>(mover).unwrap();
    t.set_local_position(Vector3::new(100.0, 0.0, 0.0));
    let mut gt = app.world.get_mut::<WorldTransform3D>(mover).unwrap();
    *gt = acacia_ecs::engine::world_transform_3d(
        Vector3::new(100.0, 0.0, 0.0).to_glam(),
        gt.rotation().to_glam(),
        gt.scale().to_glam(),
    );

    let mut exited = false;
    for _ in 0..10 {
        app.update();
        exited |= trigger_events(&app).as_deref().unwrap_or_default().iter().any(|ev| {
            ev.phase == PhysicsEventPhase::Exit
                && (ev.entity_a == sensor || ev.entity_b == sensor)
                && (ev.entity_a == mover || ev.entity_b == mover)
        });
    }

    assert!(exited, "trigger Exit event should fire when mover leaves sensor");
}

#[test]
fn layer_filtering_end_to_end() {
    let mut app = new_app();

    let body_a = app.world.spawn();
    app.world.insert(body_a, make_dynamic(0.0));
    app.world.insert(
        body_a,
        sphere_collider(0.5).with_filter(acacia_ecs::CollisionFilter { membership: 1, mask: 0 }),
    );
    insert_transform(&mut app.world, body_a, Vector3::new(-0.4, 0.0, 0.0));

    let body_b = app.world.spawn();
    app.world.insert(body_b, make_dynamic(0.0));
    app.world.insert(
        body_b,
        sphere_collider(0.5).with_filter(acacia_ecs::CollisionFilter { membership: 2, mask: 0 }),
    );
    insert_transform(&mut app.world, body_b, Vector3::new(0.4, 0.0, 0.0));

    let mut collision_between_ab = false;
    for _ in 0..60 {
        app.update();
        collision_between_ab |= collision_events(&app).as_deref().unwrap_or_default().iter().any(|ev| {
            let ids = [ev.entity_a, ev.entity_b];
            ids.contains(&body_a) && ids.contains(&body_b)
        });
    }

    assert!(
        !collision_between_ab,
        "bodies on a disabled layer pair should not generate collision events"
    );
}
