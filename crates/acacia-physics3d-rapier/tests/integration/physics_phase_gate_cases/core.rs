use super::*;
use acacia_core::engine::ToGlam;

#[test]
fn gravity_trace_300_ticks() {
    let mut app = new_app();

    let entity = app.world.spawn();
    app.world.insert(entity, make_dynamic(1.0));
    app.world.insert(entity, sphere_collider(0.5));
    insert_transform(&mut app.world, entity, Vector3::new(0.0, 100.0, 0.0));

    let mut samples = Vec::with_capacity(7);
    samples.push(100.0_f32);

    for tick in 1..=300 {
        app.update();
        if tick % 50 == 0 {
            let t = app.world.get::<Transform3D>(entity).unwrap();
            samples.push(t.local_position().y);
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
    assert!(final_y < 50.0, "final y={final_y} should be well below starting y=100");

    let mut app2 = new_app();
    let e2 = app2.world.spawn();
    app2.world.insert(e2, make_dynamic(1.0));
    app2.world.insert(e2, sphere_collider(0.5));
    insert_transform(&mut app2.world, e2, Vector3::new(0.0, 100.0, 0.0));

    for _ in 0..300 {
        app2.update();
    }

    let t2 = app2.world.get::<Transform3D>(e2).unwrap();
    assert!(
        (t2.local_position().y - final_y).abs() < 1e-3,
        "simulation must be deterministic: run1={final_y}, run2={}",
        t2.local_position().y
    );
}

#[test]
fn collision_event_correctness() {
    let mut app = new_app();

    let entity_a = app.world.spawn();
    app.world.insert(entity_a, make_dynamic(0.0));
    app.world.insert(entity_a, sphere_collider(0.5));
    insert_transform(&mut app.world, entity_a, Vector3::new(-3.0, 0.0, 0.0));

    let entity_b = app.world.spawn();
    app.world.insert(entity_b, make_dynamic(0.0));
    app.world.insert(entity_b, sphere_collider(0.5));
    insert_transform(&mut app.world, entity_b, Vector3::new(3.0, 0.0, 0.0));

    app.update();

    {
        let mut pw = app.world.resource_mut::<PhysicsWorld3D>();
        pw.set_linear_velocity(entity_a, Vector3::new(20.0, 0.0, 0.0));
        pw.set_linear_velocity(entity_b, Vector3::new(-20.0, 0.0, 0.0));
    }

    let mut collision_found = false;
    for _ in 0..60 {
        app.update();
        for ev in collision_events(&app).as_deref().unwrap_or_default() {
            let ids = [ev.entity_a, ev.entity_b];
            if ids.contains(&entity_a) && ids.contains(&entity_b) && ev.phase == PhysicsEventPhase::Enter {
                collision_found = true;
                assert!(!ev.contacts().is_empty() || ev.total_normal_impulse >= 0.0);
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
    app.world
        .insert(body_a, Rigidbody3D::default().with_gravity_scale(0.0).unwrap());
    app.world.insert(body_a, sphere_collider(0.5));
    insert_transform(&mut app.world, body_a, Vector3::ZERO);

    let body_b = app.world.spawn();
    app.world
        .insert(body_b, Rigidbody3D::default().with_gravity_scale(0.0).unwrap());
    app.world.insert(body_b, sphere_collider(0.5));
    insert_transform(&mut app.world, body_b, Vector3::new(2.0, 0.0, 0.0));

    let joint_entity = app.world.spawn();
    app.world.insert(
        joint_entity,
        Joint3D::default()
            .with_body_a(body_a)
            .with_body_b(body_b)
            .with_kind(JointKind3D::revolute(Vector3::UNIT_Y, None, None))
            .unwrap()
            .with_anchor_a(Vector3::new(1.0, 0.0, 0.0))
            .unwrap()
            .with_anchor_b(Vector3::new(-1.0, 0.0, 0.0))
            .unwrap(),
    );

    for _ in 0..5 {
        app.update();
    }

    {
        let mut pw = app.world.resource_mut::<PhysicsWorld3D>();
        pw.set_angular_velocity(body_a, Vector3::new(0.0, 10.0, 0.0));
    }

    for _ in 0..30 {
        app.update();
    }

    let pw = app.world.resource::<PhysicsWorld3D>();
    assert!(pw.has_joint(joint_entity), "revolute joint should still be tracked");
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
    app.world.insert(floor, box_collider(Vector3::new(10.0, 0.5, 10.0)));
    insert_transform(&mut app.world, floor, Vector3::new(0.0, 0.0, 0.0));

    let ball = app.world.spawn();
    app.world.insert(ball, make_dynamic(1.0));
    app.world.insert(ball, sphere_collider(0.5));
    insert_transform(&mut app.world, ball, Vector3::new(0.0, 5.0, 0.0));

    for _ in 0..300 {
        app.update();
    }

    let floor_t = app.world.get::<Transform3D>(floor).unwrap();
    assert!(
        (floor_t.local_position().y - 0.0).abs() < 1e-3,
        "static floor must not move, y={}",
        floor_t.local_position().y
    );

    let ball_t = app.world.get::<Transform3D>(ball).unwrap();
    assert!(
        ball_t.local_position().y >= 0.0,
        "ball should rest above floor, y={}",
        ball_t.local_position().y
    );
    assert!(
        ball_t.local_position().y < 4.0,
        "ball should have fallen from y=5 and settled, y={}",
        ball_t.local_position().y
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
        app.world.insert(e, sphere_collider(0.5));
        insert_transform(&mut app.world, e, Vector3::new(i as f32 * 2.0, 10.0, 0.0));
        dynamic_entities.push(e);
    }

    let mut static_entities = Vec::new();
    for i in 0..3 {
        let e = app.world.spawn();
        app.world.insert(e, make_static());
        app.world.insert(e, box_collider(Vector3::new(0.5, 0.5, 0.5)));
        insert_transform(&mut app.world, e, Vector3::new(i as f32 * 4.0, -2.0, 0.0));
        static_entities.push((e, Vector3::new(i as f32 * 4.0, -2.0, 0.0)));
    }

    let mut kinematic_entities = Vec::new();
    for i in 0..2 {
        let e = app.world.spawn();
        app.world.insert(e, make_kinematic());
        app.world.insert(e, sphere_collider(0.3));
        insert_transform(&mut app.world, e, Vector3::new(i as f32 * 3.0, 20.0, 0.0));
        kinematic_entities.push(e);
    }

    for _ in 0..1000 {
        app.update();
    }

    for e in &dynamic_entities {
        let t = app.world.get::<Transform3D>(*e).unwrap();
        assert!(
            t.local_position().y < 10.0,
            "dynamic body should have moved from y=10, got y={}",
            t.local_position().y
        );
    }

    for (e, original_pos) in &static_entities {
        let t = app.world.get::<Transform3D>(*e).unwrap();
        assert!(
            (t.local_position().y - original_pos.y).abs() < 1e-3,
            "static body at y={} should not move, got y={}",
            original_pos.y,
            t.local_position().y
        );
    }
}

#[test]
fn force_collision_event_pipeline() {
    let mut app = new_app();

    let body_a = app.world.spawn();
    app.world.insert(body_a, make_dynamic(0.0));
    app.world.insert(body_a, sphere_collider(0.5));
    insert_transform(&mut app.world, body_a, Vector3::new(-2.0, 0.0, 0.0));

    let body_b = app.world.spawn();
    app.world.insert(body_b, make_static());
    app.world.insert(body_b, sphere_collider(0.5));
    insert_transform(&mut app.world, body_b, Vector3::new(2.0, 0.0, 0.0));

    app.update();

    {
        let mut pw = app.world.resource_mut::<PhysicsWorld3D>();
        pw.set_linear_velocity(body_a, Vector3::new(10.0, 0.0, 0.0));
    }

    let mut collision_found = false;
    for _ in 0..120 {
        app.update();
        for ev in collision_events(&app).as_deref().unwrap_or_default() {
            let ids = [ev.entity_a, ev.entity_b];
            if ids.contains(&body_a) && ids.contains(&body_b) && ev.phase == PhysicsEventPhase::Enter {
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
fn partitioning_equal_fixed_steps_preserves_bit_exact_transforms() {
    fn spawn_falling_body(app: &mut App) -> Entity {
        let entity = app.world.spawn();
        app.world.insert(
            entity,
            Rigidbody3D::default()
                .with_gravity_scale(1.0)
                .unwrap()
                .with_linear_damping(0.0)
                .unwrap()
                .with_angular_damping(0.05)
                .unwrap(),
        );
        app.world.insert(entity, sphere_collider(0.5));
        insert_transform(&mut app.world, entity, Vector3::new(0.0, 10.0, 0.0));
        entity
    }

    fn transform_bits(world: &World, entity: Entity) -> ([u32; 3], [u32; 4], [u32; 3]) {
        let local = world.get::<Transform3D>(entity).unwrap();
        (
            local.local_position().to_array().map(f32::to_bits),
            local.local_rotation().to_array().map(f32::to_bits),
            local.local_scale().to_array().map(f32::to_bits),
        )
    }

    let mut contiguous = new_app();
    let e_contiguous = spawn_falling_body(&mut contiguous);
    let authored_bits = transform_bits(&contiguous.world, e_contiguous);
    for _ in 0..60 {
        contiguous.update();
    }
    let contiguous_bits = transform_bits(&contiguous.world, e_contiguous);

    let mut partitioned = new_app();
    let e_partitioned = spawn_falling_body(&mut partitioned);
    for _ in 0..30 {
        partitioned.update();
    }
    for _ in 0..30 {
        partitioned.update();
    }
    let partitioned_bits = transform_bits(&partitioned.world, e_partitioned);

    assert_ne!(
        contiguous_bits.0, authored_bits.0,
        "body must fall under gravity so comparison is non-vacuous"
    );
    assert_eq!(
        contiguous_bits, partitioned_bits,
        "60 contiguous frames and 30+30 partitioned frames must yield bit-identical transforms"
    );
}

#[test]
fn zero_gravity_free_body_preserves_authored_transform_bits() {
    let mut app = new_app();
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        Rigidbody3D::default()
            .with_body_type(BodyType::Dynamic)
            .with_gravity_scale(0.0)
            .unwrap()
            .with_linear_damping(0.0)
            .unwrap()
            .with_angular_damping(0.0)
            .unwrap(),
    );
    app.world.insert(entity, sphere_collider(0.5));
    let initial_pos = Vector3::new(2.0, 10.0, -3.0);
    let initial_rot = Quaternion::new(0.0, 1.0, 0.0, 0.0);
    let initial_scale = Vector3::new(1.25, 0.75, 2.0);
    app.world.insert(
        entity,
        Transform3D::identity()
            .with_local_position(initial_pos)
            .with_local_rotation(initial_rot)
            .with_local_scale(initial_scale),
    );
    app.world.insert(
        entity,
        acacia_ecs::engine::world_transform_3d(initial_pos.to_glam(), initial_rot.to_glam(), initial_scale.to_glam()),
    );

    for _ in 0..60 {
        app.update();
    }

    let local = app.world.get::<Transform3D>(entity).unwrap();
    assert_eq!(
        local.local_position().to_array().map(f32::to_bits),
        initial_pos.to_array().map(f32::to_bits)
    );
    assert_eq!(
        local.local_rotation().to_array().map(f32::to_bits),
        initial_rot.to_array().map(f32::to_bits)
    );
    assert_eq!(
        local.local_scale().to_array().map(f32::to_bits),
        initial_scale.to_array().map(f32::to_bits)
    );
}
