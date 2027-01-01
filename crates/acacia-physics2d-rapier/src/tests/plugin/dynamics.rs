// -------------------------------------------------------------------
// Basic body behavior
// -------------------------------------------------------------------

#[test]
fn gravity_pulls_dynamic_body_down() {
    let mut app = make_app();
    let e = spawn_dynamic(&mut app, Vector2::new(0.0, 10.0));
    for _ in 0..10 {
        app.update();
    }
    assert!(body_pos(&app, e).y < 10.0, "body should fall under gravity");
}

#[test]
fn applying_physics_settings_updates_default_world_gravity_for_simulation() {
    use acacia_app::SettingsProvider;

    let mut app = make_app();
    let applied = PhysicsSettings2D {
        gravity: Vector2::new(0.0, 12.0),
        ..PhysicsSettings2D::default()
    };
    applied.prepare_apply(&app.world).expect("valid settings")(&mut app.world);
    assert_eq!(
        app.world.resource::<PhysicsWorlds2D>().get(WorldId2D(0)).unwrap().gravity,
        Vector2::new(0.0, 12.0)
    );

    let e = spawn_dynamic(&mut app, Vector2::new(0.0, 10.0));
    for _ in 0..10 {
        app.update();
    }
    assert!(
        body_pos(&app, e).y > 10.0,
        "body should rise under applied positive Y gravity, y was {}",
        body_pos(&app, e).y
    );
}

#[test]
fn static_body_does_not_move() {
    let mut app = make_app();
    let e = app.world.spawn();
    app.world
        .insert(e, Rigidbody2D::default().with_body_type(BodyType::Static));
    app.world.insert(e, local(Vector2::new(0.0, 5.0)));
    app.world.insert(e, global(Vector2::new(0.0, 5.0)));
    for _ in 0..10 {
        app.update();
    }
    let p = body_pos(&app, e);
    assert!((p.y - 5.0).abs() < 1e-3, "static body should not move, y was {}", p.y);
}

#[test]
fn kinematic_body_not_affected_by_gravity() {
    let mut app = make_app();
    let e = app.world.spawn();
    app.world
        .insert(e, Rigidbody2D::default().with_body_type(BodyType::Kinematic));
    app.world.insert(e, local(Vector2::new(0.0, 5.0)));
    app.world.insert(e, global(Vector2::new(0.0, 5.0)));
    for _ in 0..10 {
        app.update();
    }
    let p = body_pos(&app, e);
    assert!(
        (p.y - 5.0).abs() < 1e-3,
        "kinematic body should not be pulled by gravity, y was {}",
        p.y
    );
}

#[test]
fn dynamic_body_lands_on_static_floor() {
    let mut app = make_app();
    // Floor: static box, very wide, half-height 0.1, centered at y=0.
    let floor = app.world.spawn();
    app.world
        .insert(floor, Rigidbody2D::default().with_body_type(BodyType::Static));
    app.world.insert(floor, rect(Vector2::new(10.0, 0.1)));
    app.world.insert(floor, local(Vector2::ZERO));
    app.world.insert(floor, global(Vector2::ZERO));

    // Ball: dynamic, radius 0.5, dropped from y=2.
    let ball = app.world.spawn();
    app.world.insert(ball, Rigidbody2D::default());
    app.world.insert(ball, circle(0.5));
    app.world.insert(ball, local(Vector2::new(0.0, 2.0)));
    app.world.insert(ball, global(Vector2::new(0.0, 2.0)));

    for _ in 0..120 {
        app.update();
    }
    let y = body_pos(&app, ball).y;
    assert!(
        (0.4..=0.8).contains(&y),
        "ball should rest on top of the floor (y in [0.4, 0.8]), got {}",
        y
    );
}

// -------------------------------------------------------------------
// Per-field behavior
// -------------------------------------------------------------------

#[test]
fn gravity_scale_two_falls_twice_as_far() {
    let mut app = make_app();
    let e1 = app.world.spawn();
    app.world.insert(e1, Rigidbody2D::default());
    app.world.insert(e1, circle(0.5));
    app.world.insert(e1, local(Vector2::new(0.0, 100.0)));
    app.world.insert(e1, global(Vector2::new(0.0, 100.0)));

    let e2 = app.world.spawn();
    app.world.insert(e2, Rigidbody2D::default().with_gravity_scale(2.0).unwrap());
    app.world.insert(e2, circle(0.5));
    app.world.insert(e2, local(Vector2::new(5.0, 100.0)));
    app.world.insert(e2, global(Vector2::new(5.0, 100.0)));

    for _ in 0..10 {
        app.update();
    }
    let d1 = (100.0 - body_pos(&app, e1).y).max(1e-6);
    let d2 = 100.0 - body_pos(&app, e2).y;
    let ratio = d2 / d1;
    assert!((1.8..=2.2).contains(&ratio), "expected ratio ≈ 2.0, got {}", ratio);
}

#[test]
fn freeze_rotation_pins_angular_motion() {
    let mut app = make_app();
    let e = app.world.spawn();
    app.world.insert(
        e,
        Rigidbody2D::default()
            .with_gravity_scale(0.0).unwrap()
            .with_freeze_rotation(true),
    );
    app.world.insert(e, rect(Vector2::ONE));
    app.world.insert(e, local(Vector2::ZERO));
    app.world.insert(e, global(Vector2::ZERO));
    app.update();

    app.world.resource_mut::<ForceBuffer2D>().add_torque_impulse(e, 100.0);
    for _ in 0..10 {
        app.update();
    }
    assert!(body_rot(&app, e).abs() < 1e-4);
}

#[test]
fn linear_damping_slows_motion() {
    let mut app_undamped = make_app();
    let e_un = app_undamped.world.spawn();
    app_undamped.world.insert(
        e_un,
        Rigidbody2D::default().with_gravity_scale(0.0).unwrap().with_linear_damping(0.0).unwrap(),
    );
    app_undamped.world.insert(e_un, circle(0.5));
    app_undamped.world.insert(e_un, local(Vector2::ZERO));
    app_undamped.world.insert(e_un, global(Vector2::ZERO));
    app_undamped.update();
    app_undamped
        .world
        .resource_mut::<ForceBuffer2D>()
        .add_impulse(e_un, Vector2::new(10.0, 0.0));
    for _ in 0..30 {
        app_undamped.update();
    }
    let dx_un = body_pos(&app_undamped, e_un).x;

    let mut app_damped = make_app();
    let e_d = app_damped.world.spawn();
    app_damped.world.insert(
        e_d,
        Rigidbody2D::default().with_gravity_scale(0.0).unwrap().with_linear_damping(5.0).unwrap(),
    );
    app_damped.world.insert(e_d, circle(0.5));
    app_damped.world.insert(e_d, local(Vector2::ZERO));
    app_damped.world.insert(e_d, global(Vector2::ZERO));
    app_damped.update();
    app_damped
        .world
        .resource_mut::<ForceBuffer2D>()
        .add_impulse(e_d, Vector2::new(10.0, 0.0));
    for _ in 0..30 {
        app_damped.update();
    }
    let dx_d = body_pos(&app_damped, e_d).x;

    assert!(
        dx_d < dx_un * 0.5,
        "damped body should travel less than half as far: dx_un={}, dx_d={}",
        dx_un,
        dx_d
    );
}

#[test]
fn angular_damping_slows_rotation() {
    let mut app_un = make_app();
    let e_un = app_un.world.spawn();
    app_un.world.insert(
        e_un,
        Rigidbody2D::default().with_gravity_scale(0.0).unwrap().with_angular_damping(0.0).unwrap(),
    );
    app_un.world.insert(e_un, rect(Vector2::ONE));
    app_un.world.insert(e_un, local(Vector2::ZERO));
    app_un.world.insert(e_un, global(Vector2::ZERO));
    app_un.update();
    app_un
        .world
        .resource_mut::<ForceBuffer2D>()
        .add_torque_impulse(e_un, 10.0);
    for _ in 0..30 {
        app_un.update();
    }
    let rot_un = body_rot(&app_un, e_un).abs();

    let mut app_d = make_app();
    let e_d = app_d.world.spawn();
    app_d.world.insert(
        e_d,
        Rigidbody2D::default().with_gravity_scale(0.0).unwrap().with_angular_damping(5.0).unwrap(),
    );
    app_d.world.insert(e_d, rect(Vector2::ONE));
    app_d.world.insert(e_d, local(Vector2::ZERO));
    app_d.world.insert(e_d, global(Vector2::ZERO));
    app_d.update();
    app_d
        .world
        .resource_mut::<ForceBuffer2D>()
        .add_torque_impulse(e_d, 10.0);
    for _ in 0..30 {
        app_d.update();
    }
    let rot_d = body_rot(&app_d, e_d).abs();

    assert!(
        rot_d < rot_un * 0.5,
        "damped body should rotate less than half as much: rot_un={}, rot_d={}",
        rot_un,
        rot_d
    );
}

#[test]
fn mass_override_changes_acceleration() {
    // Same collider geometry / density / force; one body uses derived mass
    // (≈ π·0.25 for a unit-density circle of radius 0.5), the other forces
    // mass to 10. The heavy body should accelerate ~40× less.
    let mut app = make_app();
    let e_default = app.world.spawn();
    app.world
        .insert(e_default, Rigidbody2D::default().with_gravity_scale(0.0).unwrap());
    app.world.insert(e_default, circle(0.5));
    app.world.insert(e_default, local(Vector2::ZERO));
    app.world.insert(e_default, global(Vector2::ZERO));

    let e_heavy = app.world.spawn();
    app.world.insert(
        e_heavy,
        Rigidbody2D::default()
            .with_gravity_scale(0.0).unwrap()
            .with_mass_override(Some(10.0)).unwrap(),
    );
    app.world.insert(e_heavy, circle(0.5));
    app.world.insert(e_heavy, local(Vector2::new(2.0, 0.0)));
    app.world.insert(e_heavy, global(Vector2::new(2.0, 0.0)));

    app.update();
    {
        let mut buf = app.world.resource_mut::<ForceBuffer2D>();
        buf.add_impulse(e_default, Vector2::new(5.0, 0.0));
        buf.add_impulse(e_heavy, Vector2::new(5.0, 0.0));
    }
    for _ in 0..10 {
        app.update();
    }
    let dx_default = body_pos(&app, e_default).x.abs();
    let dx_heavy = (body_pos(&app, e_heavy).x - 2.0).abs();
    assert!(
        dx_heavy < dx_default * 0.25,
        "heavy body must accelerate far less: dx_default={}, dx_heavy={}",
        dx_default,
        dx_heavy
    );
}

#[test]
fn freeze_position_x_pins_horizontal_motion() {
    let mut app = make_app();
    let e = app.world.spawn();
    app.world.insert(
        e,
        Rigidbody2D::default()
            .with_gravity_scale(0.0).unwrap()
            .with_freeze_position(BVec2::new(true, false)),
    );
    app.world.insert(e, circle(0.5));
    app.world.insert(e, local(Vector2::ZERO));
    app.world.insert(e, global(Vector2::ZERO));
    app.update();

    app.world
        .resource_mut::<ForceBuffer2D>()
        .add_impulse(e, Vector2::new(100.0, 50.0));
    for _ in 0..10 {
        app.update();
    }
    let p = body_pos(&app, e);
    assert!(p.x.abs() < 1e-4, "X should be pinned, was {}", p.x);
    assert!(p.y.abs() > 0.0, "Y should have moved, was {}", p.y);
}

// -------------------------------------------------------------------
// Forces
// -------------------------------------------------------------------

#[test]
fn force_via_buffer_moves_body() {
    let mut app = make_app();
    let e = app.world.spawn();
    app.world.insert(e, Rigidbody2D::default().with_gravity_scale(0.0).unwrap());
    app.world.insert(e, circle(0.5));
    app.world.insert(e, local(Vector2::ZERO));
    app.world.insert(e, global(Vector2::ZERO));
    app.update();

    app.world
        .resource_mut::<ForceBuffer2D>()
        .add_force(e, Vector2::new(1000.0, 0.0));
    for _ in 0..5 {
        app.update();
    }
    assert!(body_pos(&app, e).x > 0.0);
}

#[test]
fn impulse_via_buffer_moves_body() {
    let mut app = make_app();
    let e = app.world.spawn();
    app.world.insert(e, Rigidbody2D::default().with_gravity_scale(0.0).unwrap());
    app.world.insert(e, circle(0.5));
    app.world.insert(e, local(Vector2::ZERO));
    app.world.insert(e, global(Vector2::ZERO));
    app.update();

    app.world
        .resource_mut::<ForceBuffer2D>()
        .add_impulse(e, Vector2::new(10.0, 0.0));
    app.update();
    assert!(body_pos(&app, e).x > 0.0);
}

#[test]
fn torque_impulse_via_buffer_rotates_body() {
    let mut app = make_app();
    let e = app.world.spawn();
    app.world.insert(e, Rigidbody2D::default().with_gravity_scale(0.0).unwrap());
    app.world.insert(e, rect(Vector2::ONE));
    app.world.insert(e, local(Vector2::ZERO));
    app.world.insert(e, global(Vector2::ZERO));
    app.update();

    app.world.resource_mut::<ForceBuffer2D>().add_torque_impulse(e, 10.0);
    for _ in 0..5 {
        app.update();
    }
    assert!(body_rot(&app, e).abs() > 0.0, "body should have rotated");
}

#[test]
fn torque_via_buffer_rotates_body() {
    let mut app = make_app();
    let e = app.world.spawn();
    app.world.insert(
        e,
        Rigidbody2D::default().with_gravity_scale(0.0).unwrap().with_angular_damping(0.0).unwrap(),
    );
    app.world.insert(e, rect(Vector2::ONE));
    app.world.insert(e, local(Vector2::ZERO));
    app.world.insert(e, global(Vector2::ZERO));
    app.update();

    // Add a continuous torque every frame so the body accumulates angular
    // velocity (rapier clears `add_torque` between steps).
    for _ in 0..10 {
        app.world.resource_mut::<ForceBuffer2D>().add_torque(e, 50.0);
        app.update();
    }
    assert!(
        body_rot(&app, e).abs() > 1e-3,
        "body should have rotated under continuous torque, rot was {}",
        body_rot(&app, e)
    );
}

#[test]
fn force_at_point_torques_body() {
    // Apply an off-center impulse to a square body. The body should both
    // translate (linear component) AND rotate (torque arm from offset).
    let mut app = make_app();
    let e = app.world.spawn();
    app.world.insert(
        e,
        Rigidbody2D::default().with_gravity_scale(0.0).unwrap().with_angular_damping(0.0).unwrap(),
    );
    app.world.insert(e, rect(Vector2::ONE));
    app.world.insert(e, local(Vector2::ZERO));
    app.world.insert(e, global(Vector2::ZERO));
    app.update();

    // Impulse along +X applied at world-space point (0, 1), i.e. above the
    // body's center of mass. Creates a CCW torque arm.
    app.world
        .resource_mut::<ForceBuffer2D>()
        .add_impulse_at_point(e, Vector2::new(5.0, 0.0), Vector2::new(0.0, 1.0));
    for _ in 0..5 {
        app.update();
    }
    let p = body_pos(&app, e);
    let r = body_rot(&app, e);
    assert!(p.x > 0.0, "body should translate along +X, x was {}", p.x);
    assert!(
        r.abs() > 1e-4,
        "off-center impulse must produce rotation, rot was {}",
        r
    );
}

// -------------------------------------------------------------------
// Lifecycle / change detection
// -------------------------------------------------------------------

#[test]
fn collider_shape_change_detected_at_runtime() {
    let mut app = make_app();
    let e = app.world.spawn();
    app.world.insert(e, Rigidbody2D::default());
    app.world.insert(e, rect(Vector2::ONE));
    app.world.insert(e, local(Vector2::ZERO));
    app.world.insert(e, global(Vector2::ZERO));
    for _ in 0..2 {
        app.update();
    }
    {
        let worlds = app.world.resource::<PhysicsWorlds2D>();
        let pw = worlds
            .get(WorldId2D(0))
            .unwrap()
            .backend_as_any()
            .downcast_ref::<RapierBackend2D>()
            .expect("rapier backend");
        let ch = pw.lookup_collider(e).expect("collider should exist");
        let col = pw.core.collider_set.get(ch).expect("rapier collider present");
        assert!(col.shape().as_cuboid().is_some(), "initial shape should be a cuboid");
    }

    app.world.insert(e, circle(2.0));
    app.update();

    let worlds = app.world.resource::<PhysicsWorlds2D>();
    let pw = worlds
        .get(WorldId2D(0))
        .unwrap()
        .backend_as_any()
        .downcast_ref::<RapierBackend2D>()
        .expect("rapier backend");
    let ch = pw.lookup_collider(e).expect("collider should exist");
    let col = pw.core.collider_set.get(ch).expect("rapier collider present");
    let ball = col.shape().as_ball().expect("shape should be a ball now");
    assert!(
        (ball.radius - 2.0).abs() < 1e-5,
        "radius should be 2.0, got {}",
        ball.radius
    );
}

#[test]
fn a_collider_shape_set_in_place_reaches_the_backend() {
    let mut app = make_app();
    let e = app.world.spawn();
    app.world.insert(e, Rigidbody2D::default());
    app.world.insert(e, rect(Vector2::ONE));
    app.world.insert(e, local(Vector2::ZERO));
    app.world.insert(e, global(Vector2::ZERO));
    for _ in 0..2 {
        app.update();
    }

    app.world
        .get_component_mut::<Collider2D>(e)
        .unwrap()
        .set_shape(ColliderShape2D::circle(2.0)).unwrap();
    app.update();

    let worlds = app.world.resource::<PhysicsWorlds2D>();
    let pw = worlds
        .get(WorldId2D(0))
        .unwrap()
        .backend_as_any()
        .downcast_ref::<RapierBackend2D>()
        .expect("rapier backend");
    let ch = pw.lookup_collider(e).expect("collider should exist");
    let col = pw.core.collider_set.get(ch).expect("rapier collider present");
    assert_eq!(col.shape().as_ball().map(|ball| ball.radius), Some(2.0));
}
