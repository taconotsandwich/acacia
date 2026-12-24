use super::*;

// -------------------------------------------------------------------------
// 4. Force buffer — apply known force/impulse and assert analytical position
//    drift. Stage 1 has no public velocity read accessor (mirrors 3D — only a
//    `set_velocity` is exposed there), so we observe the integrated position
//    over N ticks via `WorldTransform2D`.
//    Direct (non-snapshot) numeric assertion.
// -------------------------------------------------------------------------

#[test]
fn force_buffer_impulse_produces_analytical_delta_v() {
    // Impulse: gives instantaneous Δv = j/m. With no gravity / no damping /
    // no further forces, that velocity persists, so over N ticks the body
    // drifts x ≈ (j/m) · N · dt along the impulse axis.
    let mass: f32 = 4.0;
    let impulse_x: f32 = 8.0;
    let dt: f32 = 1.0 / 60.0; // matches PhysicsSettings2D::default().fixed_timestep
    let ticks: u32 = 10;
    // v = j/m = 2.0; expected x = 2.0 * 10 * (1/60) ≈ 0.3333.
    let expected_x = (impulse_x / mass) * (ticks as f32) * dt;

    let mut app = new_app();
    let e = app.world.spawn();
    app.world.insert(
        e,
        Rigidbody2D::default()
            .with_gravity_scale(0.0)
            .with_linear_damping(0.0)
            .with_mass_override(Some(mass)),
    );
    // mass_override needs to coexist with a collider so the body has the
    // expected mass-property pipeline (zero density + additional mass).
    app.world.insert(e, circle(0.5));
    insert_transform_2d(&mut app.world, e, Vec2::ZERO);

    // One tick to wire the body into rapier with the requested mass.
    app.update();

    // Apply the impulse exactly once, then integrate `ticks` further steps.
    app.world
        .resource_mut::<ForceBuffer2D>()
        .add_impulse(e, Vec2::new(impulse_x, 0.0));
    for _ in 0..ticks {
        app.update();
    }

    // Observe integrated position via WorldTransform2D (same as gravity_trace).
    let pos = app.world.get::<WorldTransform2D>(e).unwrap().position();
    assert!(
        (pos.x - expected_x).abs() < 1e-3,
        "impulse drift x ≈ (j/m)·N·dt should be {}, got x={}",
        expected_x,
        pos.x
    );
    assert!(
        pos.y.abs() < 1e-3,
        "impulse along +X should not produce y drift, got y={}",
        pos.y
    );
}

#[test]
fn force_buffer_force_produces_analytical_delta_v() {
    // Force: gives Δv per tick of (f/m)·dt. Held constant for N ticks under
    // constant-acceleration kinematics, position drift is approximately
    // x ≈ 0.5 · (f/m) · (N·dt)². Allow a 5% relative tolerance to account for
    // rapier's semi-implicit Euler (cumulative position differs slightly from
    // the closed-form continuous integral).
    let mass: f32 = 2.0;
    let force_x: f32 = 12.0;
    let dt: f32 = 1.0 / 60.0; // matches PhysicsSettings2D::default().fixed_timestep
    let ticks: u32 = 10;
    // a = f/m = 6.0; t = N*dt ≈ 0.1667; expected x ≈ 0.5 · 6 · 0.1667² ≈ 0.0833.
    let accel = force_x / mass;
    let total_time = (ticks as f32) * dt;
    let expected_x = 0.5 * accel * total_time * total_time;
    let rel_tol = 0.05_f32;

    let mut app = new_app();
    let e = app.world.spawn();
    app.world.insert(
        e,
        Rigidbody2D::default()
            .with_gravity_scale(0.0)
            .with_linear_damping(0.0)
            .with_mass_override(Some(mass)),
    );
    app.world.insert(e, circle(0.5));
    insert_transform_2d(&mut app.world, e, Vec2::ZERO);

    app.update();

    // ForceBuffer2D buffers one `add(Force)` per tick which translates to a
    // single `body.add_force` call. In rapier 2D 0.32, `user_force` persists
    // across `pipeline.step` calls (it is only reset via `reset_forces`), so
    // a single buffer entry models a continuous force held over `ticks`
    // outer steps. (Re-adding each tick would multiply the force linearly —
    // not the analytical "constant force" we want to verify.)
    app.world
        .resource_mut::<ForceBuffer2D>()
        .add_force(e, Vec2::new(force_x, 0.0));
    for _ in 0..ticks {
        app.update();
    }

    let pos = app.world.get::<WorldTransform2D>(e).unwrap().position();
    let rel_err = (pos.x - expected_x).abs() / expected_x;
    assert!(
        rel_err < rel_tol,
        "force drift x ≈ 0.5·(f/m)·(N·dt)² should be ≈ {} (within {}% rel), got x={} (rel err {})",
        expected_x,
        rel_tol * 100.0,
        pos.x,
        rel_err
    );
    assert!(
        pos.y.abs() < 1e-3,
        "force along +X should not produce y drift, got y={}",
        pos.y
    );
}

// -------------------------------------------------------------------------
// 5. Multi-world isolation — two bodies in WorldId2D(0) and WorldId2D(1) at
//    the same position with conflicting velocities. Assert they don't affect
//    each other. Per-world gravity override: zero gravity in world 1 ⇒ its
//    body does not fall.
// -------------------------------------------------------------------------

#[test]
fn multi_world_bodies_are_isolated() {
    let mut app = new_app();

    // Pre-create world 1 with zero gravity so its body never gains velocity
    // from default gravity.
    app.world
        .resource_mut::<PhysicsWorlds2D>()
        .get_or_default(WorldId2D(1))
        .gravity = Vec2::ZERO;

    // Body 0: in world 0, dynamic, default gravity, at (0, 5).
    let e0 = app.world.spawn();
    app.world.insert(e0, Rigidbody2D::default().with_world_id(0));
    app.world.insert(e0, circle(0.5));
    insert_transform_2d(&mut app.world, e0, Vec2::new(0.0, 5.0));

    // Body 1: in world 1, dynamic, default gravity field (overridden to zero
    // at the world level), at the SAME position (0, 5).
    let e1 = app.world.spawn();
    app.world.insert(e1, Rigidbody2D::default().with_world_id(1));
    app.world.insert(e1, circle(0.5));
    insert_transform_2d(&mut app.world, e1, Vec2::new(0.0, 5.0));

    for _ in 0..20 {
        app.update();
    }

    let p0 = app.world.get::<WorldTransform2D>(e0).unwrap().position();
    let p1 = app.world.get::<WorldTransform2D>(e1).unwrap().position();

    // World-0 body must have fallen (gravity at -9.81).
    assert!(p0.y < 5.0, "world-0 body should fall under gravity, y was {}", p0.y);
    // World-1 body must NOT move — its world's gravity is zero, and the
    // world-0 body's collider must not exist in world 1 (so no contact force
    // from coincident spawn position).
    assert!(
        (p1.y - 5.0).abs() < 1e-3 && p1.x.abs() < 1e-3,
        "world-1 body must stay at (0, 5) (gravity=0, isolated), got ({}, {})",
        p1.x,
        p1.y
    );

    // Sanity: each world tracks only its own body.
    let pw = app.world.resource::<PhysicsWorlds2D>();
    let w0 = pw.get(WorldId2D(0)).unwrap();
    let w1 = pw.get(WorldId2D(1)).unwrap();
    assert!(w0.has_body(e0));
    assert!(!w0.has_body(e1));
    assert!(w1.has_body(e1));
    assert!(!w1.has_body(e0));
}

// -------------------------------------------------------------------------
// 6. Layer filtering — two bodies on different layers. Permissive masks → they
//    collide. After `excluding the other membership` no collision event
//    fires. Direct assertion (event count), not a snapshot.
// -------------------------------------------------------------------------

#[test]
fn layer_filter_disable_blocks_collision_event() {
    // Run 1: permissive masks — bodies on layers 1 and 2 should collide.
    let mut app_default = new_app();
    let a_default = app_default.world.spawn();
    app_default.world.insert(a_default, make_dynamic(0.0));
    app_default.world.insert(
        a_default,
        circle(0.5).with_filter(acacia_ecs::CollisionFilter {
            membership: 2,
            mask: u32::MAX,
        }),
    );
    insert_transform_2d(&mut app_default.world, a_default, Vec2::new(-0.3, 0.0));

    let b_default = app_default.world.spawn();
    app_default.world.insert(b_default, make_dynamic(0.0));
    app_default.world.insert(
        b_default,
        circle(0.5).with_filter(acacia_ecs::CollisionFilter {
            membership: 4,
            mask: u32::MAX,
        }),
    );
    insert_transform_2d(&mut app_default.world, b_default, Vec2::new(0.3, 0.0));

    let mut default_enter_seen = false;
    for _ in 0..30 {
        app_default.update();
        if collision_events_for_pair(&app_default, a_default, b_default)
            .iter()
            .any(|(_, _, k)| *k == "Enter")
        {
            default_enter_seen = true;
            break;
        }
    }
    assert!(
        default_enter_seen,
        "with permissive masks, bodies on layers 1 and 2 should collide (Enter fires)"
    );

    // Run 2: disable layer pair (1, 2) on a fresh app — no Enter event for the pair.
    let mut app_disabled = new_app();

    let a_dis = app_disabled.world.spawn();
    app_disabled.world.insert(a_dis, make_dynamic(0.0));
    app_disabled.world.insert(
        a_dis,
        circle(0.5).with_filter(acacia_ecs::CollisionFilter {
            membership: 2,
            mask: !4,
        }),
    );
    insert_transform_2d(&mut app_disabled.world, a_dis, Vec2::new(-0.3, 0.0));

    let b_dis = app_disabled.world.spawn();
    app_disabled.world.insert(b_dis, make_dynamic(0.0));
    app_disabled.world.insert(
        b_dis,
        circle(0.5).with_filter(acacia_ecs::CollisionFilter {
            membership: 4,
            mask: u32::MAX,
        }),
    );
    insert_transform_2d(&mut app_disabled.world, b_dis, Vec2::new(0.3, 0.0));

    let mut disabled_event_count = 0usize;
    let mut trigger_count = 0usize;
    for _ in 0..30 {
        app_disabled.update();
        disabled_event_count += collision_events_for_pair(&app_disabled, a_dis, b_dis).len();
        trigger_count += trigger_events_for_pair(&app_disabled, a_dis, b_dis).len();
    }
    assert_eq!(
        disabled_event_count, 0,
        "disabled layer pair (1, 2) should produce zero CollisionEvent2D for the pair, got {}",
        disabled_event_count
    );
    assert_eq!(
        trigger_count, 0,
        "disabled layer pair (1, 2) should produce zero TriggerEvent2D for the pair, got {}",
        trigger_count
    );
}

// -------------------------------------------------------------------------
// 7. Interpolation publish — body with `Interpolation::Interpolate` has
//    `PrevWorldTransform2D` updated each tick to the previous frame's
//    `WorldTransform2D`. Per writeback.rs:10-51 + sync.rs:184-209, the
//    shadow component is inserted UNCONDITIONALLY for every Rigidbody2D
//    entity (regardless of `Interpolation` mode); the renderer only reads
//    it when interpolation == Interpolate. So we assert: both modes have a
//    shadow component, and after a step the Interpolate body's shadow ==
//    previous frame's WorldTransform2D.
// -------------------------------------------------------------------------

#[test]
fn interpolation_publish_writes_previous_global_each_tick() {
    let mut app = new_app();

    // Body A: Interpolate mode.
    let a = app.world.spawn();
    app.world
        .insert(a, Rigidbody2D::default().with_interpolation(Interpolation::Interpolate));
    app.world.insert(a, circle(0.5));
    insert_transform_2d(&mut app.world, a, Vec2::new(0.0, 10.0));

    // Body B: None mode (default).
    let b = app.world.spawn();
    app.world.insert(b, Rigidbody2D::default());
    app.world.insert(b, circle(0.5));
    insert_transform_2d(&mut app.world, b, Vec2::new(5.0, 10.0));

    app.update();
    let g_a_1 = app.world.get::<WorldTransform2D>(a).unwrap().position().y;
    let g_b_1 = app.world.get::<WorldTransform2D>(b).unwrap().position().y;
    app.update();
    let g_a_2 = app.world.get::<WorldTransform2D>(a).unwrap().position().y;
    let g_b_2 = app.world.get::<WorldTransform2D>(b).unwrap().position().y;

    // Both bodies must have a PrevWorldTransform2D shadow (it's inserted
    // unconditionally — see lib.rs comment and writeback.rs:10-51).
    let prev_a = app
        .world
        .get::<PrevWorldTransform2D>(a)
        .expect("Interpolate body must have PrevWorldTransform2D");
    let prev_b = app
        .world
        .get::<PrevWorldTransform2D>(b)
        .expect("None body must also have PrevWorldTransform2D (inserted unconditionally)");

    // Sanity that the bodies are actually falling.
    assert!(g_a_2 < g_a_1, "Interpolate body should fall (y decreasing)");
    assert!(g_b_2 < g_b_1, "None body should also fall (y decreasing)");

    // The Interpolate body's shadow must equal the *previous* tick's
    // global y — i.e. publication is happening.
    assert!(
        (prev_a.position.y - g_a_1).abs() < 1e-3,
        "Interpolate body prev.y (after tick 2) should equal tick-1 global y: prev={}, g1={}",
        prev_a.position.y,
        g_a_1
    );

    // The None body's shadow ALSO publishes (per writeback.rs:write_prev
    // — unconditionally writes the prev global). Match the actual
    // behavior: the field is there, and the field tracks. The renderer is what
    // chooses to read it based on interpolation mode.
    assert!(
        (prev_b.position.y - g_b_1).abs() < 1e-3,
        "None body's shadow currently also tracks prev global (writeback writes unconditionally): prev={}, g1={}",
        prev_b.position.y,
        g_b_1
    );
    drop(prev_a);
    drop(prev_b);

    // PreviousPoseReader2D reads PrevWorldTransform2D only when
    // Rigidbody2D::interpolation() == Interpolation::Interpolate.
    let curr_a = *app.world.get::<WorldTransform2D>(a).unwrap();
    let curr_b = *app.world.get::<WorldTransform2D>(b).unwrap();
    let vis_a = acacia_ecs::engine::visual_world_transform_2d(&app.world, a, &curr_a, 0.5);
    let vis_b = acacia_ecs::engine::visual_world_transform_2d(&app.world, b, &curr_b, 0.5);
    assert!(
        (vis_a.position().y - 0.5 * (g_a_1 + g_a_2)).abs() < 1e-3,
        "Interpolate body visual pose at alpha=0.5 must blend prev and current: got {}, expected {}",
        vis_a.position().y,
        0.5 * (g_a_1 + g_a_2)
    );
    assert!(
        (vis_b.position().y - g_b_2).abs() < 1e-6,
        "Interpolation::None body visual pose must stay at current global y: got {}, expected {}",
        vis_b.position().y,
        g_b_2
    );

    // Toggling body A back to Interpolation::None immediately stops interpolating.
    app.world
        .get_component_mut::<Rigidbody2D>(a)
        .unwrap()
        .set_interpolation(Interpolation::None);
    let vis_a_off = acacia_ecs::engine::visual_world_transform_2d(&app.world, a, &curr_a, 0.5);
    assert!(
        (vis_a_off.position().y - g_a_2).abs() < 1e-6,
        "toggling Interpolation::Interpolate -> None must read authoritative global y"
    );
}

// -------------------------------------------------------------------------
// 8. 3D/2D coexistence. The 2D crate doesn't depend on `acacia-physics`, so
//    the full 2D-and-3D coexistence test, which needs both physics crates,
//    lives in `crates/acacia-physics-integration/tests/integration/physics2d3d_parallel.rs`.
//    Here we cover only the slice of coexistence we CAN cover from this crate:
//    two `PhysicsPlugin2D` bodies in different World2DIds coexist without
//    cross-talk (effectively a multi-world rerun, but framed as the analogue
//    of the 3D-vs-2D parallel scenario).
// -------------------------------------------------------------------------

#[test]
fn two_worlds_step_independently_in_one_app() {
    let mut app = new_app();

    let e_w0 = app.world.spawn();
    app.world.insert(e_w0, Rigidbody2D::default().with_world_id(0));
    app.world.insert(e_w0, circle(0.5));
    insert_transform_2d(&mut app.world, e_w0, Vec2::new(0.0, 10.0));

    let e_w7 = app.world.spawn();
    app.world.insert(e_w7, Rigidbody2D::default().with_world_id(7));
    app.world.insert(e_w7, circle(0.5));
    insert_transform_2d(&mut app.world, e_w7, Vec2::new(0.0, 10.0));

    for _ in 0..30 {
        app.update();
    }

    let y0 = app.world.get::<WorldTransform2D>(e_w0).unwrap().position().y;
    let y7 = app.world.get::<WorldTransform2D>(e_w7).unwrap().position().y;

    assert!(y0 < 10.0, "world 0 body should fall, y was {}", y0);
    assert!(y7 < 10.0, "world 7 body should fall, y was {}", y7);
    // Two independent physics worlds with identical config and identical
    // starting state must produce the same fall distance.
    assert!(
        (y0 - y7).abs() < 1e-3,
        "two physics worlds under identical config must agree on fall distance: y0={}, y7={}",
        y0,
        y7
    );
}
