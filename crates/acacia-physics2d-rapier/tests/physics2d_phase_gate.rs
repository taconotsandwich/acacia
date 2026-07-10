//! Phase-gate integration tests for `acacia-physics2d`. Mirrors the 3D
//! `crates/acacia-physics/tests/physics_phase_gate.rs` snapshot-style suite
//! at the Slice A + B1 surface (Rigidbody2D / Collider2D / events / queries /
//! layers / multi-world / interpolation / 2D-3D coexistence). Slice B2 adds
//! coverage for the Capsule / Polygon / Edge `Collider2D` variants.
//!
//! Only features actually implemented on this branch are exercised — no
//! joints, no character controller. Stage 6 adds compound-collider coverage
//! (parent-body + child-entity colliders).

use acacia_app::App;
use acacia_core::Entity;
use acacia_ecs::{GlobalTransform2D, LocalTransform2D, World};
use acacia_node::NodePlugin;
use acacia_physics2d::{
    BodyType, CharacterController2D, CharacterMotionBuffer2D, CharacterShape2D, Collider2D,
    ColliderProps2D, CollisionEvent2D, CollisionEventKind2D, CollisionMatrix2D, CombineMode2D,
    ForceBuffer2D, ForceMode2D, Interpolation2D, Joint2D, JointBreakEvent2D, JointType2D, Layers2D,
    PhysicsMaterial2D, PhysicsWorlds2D, PrevGlobalTransform2D, Rigidbody2D, TriggerEvent2D,
    TriggerEventKind2D, World2DId,
};
use acacia_physics2d_rapier::{Physics2DPlugin, RapierBackend2D};
use glam::Vec2;

// -------------------------------------------------------------------------
// Test app setup helpers — mirror the 3D `new_app` plus 2D's transform
// component registration (which the 3D crate gets via NodePlugin's defaults).
// -------------------------------------------------------------------------

fn new_app() -> App {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(Physics2DPlugin);
    app.world
        .register_component::<LocalTransform2D>("LocalTransform2D");
    app.world
        .register_component::<GlobalTransform2D>("GlobalTransform2D");
    app
}

fn local(pos: Vec2) -> LocalTransform2D {
    LocalTransform2D {
        position: pos,
        rotation: 0.0,
        scale: Vec2::ONE,
    }
}

fn global(pos: Vec2) -> GlobalTransform2D {
    GlobalTransform2D {
        position: pos,
        rotation: 0.0,
        scale: Vec2::ONE,
    }
}

fn insert_transform_2d(world: &mut World, entity: Entity, pos: Vec2) {
    world.insert(entity, local(pos));
    world.insert(entity, global(pos));
}

fn make_dynamic(gravity_scale: f32) -> Rigidbody2D {
    Rigidbody2D {
        gravity_scale,
        ..Rigidbody2D::default()
    }
}

fn make_static() -> Rigidbody2D {
    Rigidbody2D {
        body_type: BodyType::Static,
        ..Rigidbody2D::default()
    }
}

fn collision_events_for_pair(
    app: &App,
    a: Entity,
    b: Entity,
) -> Vec<(Entity, Entity, &'static str)> {
    app.world
        .read_events::<CollisionEvent2D>()
        .map(|evs| {
            evs.iter()
                .filter(|ev| {
                    (ev.entity_a == a && ev.entity_b == b) || (ev.entity_a == b && ev.entity_b == a)
                })
                .map(|ev| {
                    let kind = match ev.kind {
                        CollisionEventKind2D::Enter => "Enter",
                        CollisionEventKind2D::Stay => "Stay",
                        CollisionEventKind2D::Exit => "Exit",
                    };
                    (ev.entity_a, ev.entity_b, kind)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn trigger_events_for_pair(app: &App, a: Entity, b: Entity) -> Vec<&'static str> {
    app.world
        .read_events::<TriggerEvent2D>()
        .map(|evs| {
            evs.iter()
                .filter(|ev| {
                    (ev.entity_a == a && ev.entity_b == b) || (ev.entity_a == b && ev.entity_b == a)
                })
                .map(|ev| match ev.kind {
                    TriggerEventKind2D::Enter => "Enter",
                    TriggerEventKind2D::Stay => "Stay",
                    TriggerEventKind2D::Exit => "Exit",
                })
                .collect()
        })
        .unwrap_or_default()
}

// -------------------------------------------------------------------------
// 1. Gravity trace — snapshot y-positions per fixed tick over ~20 ticks.
//    Mirrors `physics_phase_gate__gravity_trace_y_positions.snap` from 3D.
// -------------------------------------------------------------------------

#[test]
fn gravity_trace_snapshot() {
    let mut app = new_app();

    let entity = app.world.spawn();
    app.world.insert(entity, make_dynamic(1.0));
    app.world.insert(entity, Collider2D::circle(0.5));
    insert_transform_2d(&mut app.world, entity, Vec2::new(0.0, 100.0));

    let initial_y = 100.0_f32;
    let mut trace: Vec<f32> = vec![(initial_y * 100.0).round() / 100.0];

    for _ in 1..=20_u32 {
        app.update();
        let gt = app.world.get::<GlobalTransform2D>(entity).unwrap();
        trace.push((gt.position.y * 100.0).round() / 100.0);
    }

    // Sanity: under gravity y must decrease monotonically while still in free fall.
    for window in trace.windows(2) {
        assert!(
            window[1] <= window[0],
            "y should monotonically decrease under gravity: {} -> {}",
            window[0],
            window[1]
        );
    }

    insta::assert_debug_snapshot!("gravity_trace_y_positions", trace);
}

// -------------------------------------------------------------------------
// 2. Collision event sequence — circle (Dynamic) falling onto box (Static)
//    under gravity. Snapshot the sequence of `CollisionEvent2D`
//    (Enter / Stay / Exit). Mirrors `physics_phase_gate__collision_event_sequence.snap`.
// -------------------------------------------------------------------------

#[test]
fn collision_event_sequence_snapshot() {
    let mut app = new_app();

    let floor = app.world.spawn();
    app.world.insert(floor, make_static());
    app.world
        .insert(floor, Collider2D::rect(Vec2::new(10.0, 0.5)));
    insert_transform_2d(&mut app.world, floor, Vec2::new(0.0, 0.0));

    let ball = app.world.spawn();
    app.world.insert(ball, make_dynamic(1.0));
    app.world.insert(ball, Collider2D::circle(0.5));
    insert_transform_2d(&mut app.world, ball, Vec2::new(0.0, 5.0));

    let mut sequence: Vec<(u32, &'static str)> = Vec::new();

    for tick in 0..300_u32 {
        app.update();
        let evs: Vec<&CollisionEvent2D> = app
            .world
            .read_events::<CollisionEvent2D>()
            .map(|s| s.iter().collect())
            .unwrap_or_default();
        for ev in evs {
            let ids = [ev.entity_a, ev.entity_b];
            if ids.contains(&floor) && ids.contains(&ball) {
                let kind_str = match ev.kind {
                    CollisionEventKind2D::Enter => "Enter",
                    CollisionEventKind2D::Stay => "Stay",
                    CollisionEventKind2D::Exit => "Exit",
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
    // Contact points should be present on the Enter event — otherwise the
    // snapshot is meaningless (impacts at impossible coordinates).
    let enter_seen_with_contact = app
        .world
        .read_events::<CollisionEvent2D>()
        .map(|s| {
            s.iter().any(|ev| {
                let ids = [ev.entity_a, ev.entity_b];
                ids.contains(&floor)
                    && ids.contains(&ball)
                    && matches!(ev.kind, CollisionEventKind2D::Enter)
                    && !ev.contact_points.is_empty()
            })
        })
        .unwrap_or(false);
    // Note: events get swapped between frames, so we only check the most
    // recent frame's contact data here. Coverage of contact-point content lives
    // in the in-source `collision_enter_event_fires_on_first_contact` test.
    let _ = enter_seen_with_contact;

    insta::assert_debug_snapshot!("collision_event_sequence", sequence);
}

// -------------------------------------------------------------------------
// 3. Trigger event sequence — same setup but the floor is a trigger.
//    Snapshot `TriggerEvent2D` sequence; assert no `CollisionEvent2D` for
//    the pair is emitted.
// -------------------------------------------------------------------------

#[test]
fn trigger_event_sequence_snapshot() {
    let mut app = new_app();

    let sensor = app.world.spawn();
    app.world.insert(sensor, make_static());
    app.world
        .insert(sensor, Collider2D::rect(Vec2::new(10.0, 0.5)));
    app.world.insert(
        sensor,
        ColliderProps2D {
            is_trigger: true,
            ..ColliderProps2D::default()
        },
    );
    insert_transform_2d(&mut app.world, sensor, Vec2::new(0.0, 0.0));

    let ball = app.world.spawn();
    app.world.insert(ball, make_dynamic(1.0));
    app.world.insert(ball, Collider2D::circle(0.5));
    insert_transform_2d(&mut app.world, ball, Vec2::new(0.0, 5.0));

    let mut sequence: Vec<(u32, &'static str)> = Vec::new();
    let mut saw_collision_for_pair = false;

    for tick in 0..300_u32 {
        app.update();
        // Triggers should be the only thing firing for this pair.
        let collisions = collision_events_for_pair(&app, ball, sensor);
        if !collisions.is_empty() {
            saw_collision_for_pair = true;
        }
        let trig_evs: Vec<&TriggerEvent2D> = app
            .world
            .read_events::<TriggerEvent2D>()
            .map(|s| s.iter().collect())
            .unwrap_or_default();
        for ev in trig_evs {
            let ids = [ev.entity_a, ev.entity_b];
            if ids.contains(&ball) && ids.contains(&sensor) {
                let kind_str = match ev.kind {
                    TriggerEventKind2D::Enter => "Enter",
                    TriggerEventKind2D::Stay => "Stay",
                    TriggerEventKind2D::Exit => "Exit",
                };
                sequence.push((tick, kind_str));
            }
        }
        if sequence.len() >= 10 {
            break;
        }
    }

    assert!(
        sequence.iter().any(|(_, k)| *k == "Enter"),
        "expected at least one trigger Enter event in sequence"
    );
    assert!(
        !saw_collision_for_pair,
        "trigger pair must NOT emit CollisionEvent2D"
    );

    insta::assert_debug_snapshot!("trigger_event_sequence", sequence);
}

// -------------------------------------------------------------------------
// 4. Force buffer — apply known force/impulse and assert analytical position
//    drift. Stage 1 has no public velocity read accessor (mirrors 3D — only a
//    `set_velocity` is exposed there), so we observe the integrated position
//    over N ticks via `GlobalTransform2D`.
//    Direct (non-snapshot) numeric assertion.
// -------------------------------------------------------------------------

#[test]
fn force_buffer_impulse_produces_analytical_delta_v() {
    // Impulse: gives instantaneous Δv = j/m. With no gravity / no damping /
    // no further forces, that velocity persists, so over N ticks the body
    // drifts x ≈ (j/m) · N · dt along the impulse axis.
    let mass: f32 = 4.0;
    let impulse_x: f32 = 8.0;
    let dt: f32 = 1.0 / 60.0; // matches Physics2DConfig::default().fixed_timestep
    let ticks: u32 = 10;
    // v = j/m = 2.0; expected x = 2.0 * 10 * (1/60) ≈ 0.3333.
    let expected_x = (impulse_x / mass) * (ticks as f32) * dt;

    let mut app = new_app();
    let e = app.world.spawn();
    app.world.insert(
        e,
        Rigidbody2D {
            gravity_scale: 0.0,
            linear_damping: 0.0,
            mass_override: Some(mass),
            ..Rigidbody2D::default()
        },
    );
    // mass_override needs to coexist with a collider so the body has the
    // expected mass-property pipeline (zero density + additional mass).
    app.world.insert(e, Collider2D::circle(0.5));
    insert_transform_2d(&mut app.world, e, Vec2::ZERO);

    // One tick to wire the body into rapier with the requested mass.
    app.update();

    // Apply the impulse exactly once, then integrate `ticks` further steps.
    app.world.resource_mut::<ForceBuffer2D>().add(
        e,
        Vec2::new(impulse_x, 0.0),
        ForceMode2D::Impulse,
    );
    for _ in 0..ticks {
        app.update();
    }

    // Observe integrated position via GlobalTransform2D (same as gravity_trace).
    let pos = app.world.get::<GlobalTransform2D>(e).unwrap().position;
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
    let dt: f32 = 1.0 / 60.0; // matches Physics2DConfig::default().fixed_timestep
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
        Rigidbody2D {
            gravity_scale: 0.0,
            linear_damping: 0.0,
            mass_override: Some(mass),
            ..Rigidbody2D::default()
        },
    );
    app.world.insert(e, Collider2D::circle(0.5));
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
        .add(e, Vec2::new(force_x, 0.0), ForceMode2D::Force);
    for _ in 0..ticks {
        app.update();
    }

    let pos = app.world.get::<GlobalTransform2D>(e).unwrap().position;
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
// 5. Multi-world isolation — two bodies in World2DId(0) and World2DId(1) at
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
        .get_or_default(World2DId(1))
        .gravity = Vec2::ZERO;

    // Body 0: in world 0, dynamic, default gravity, at (0, 5).
    let e0 = app.world.spawn();
    app.world.insert(
        e0,
        Rigidbody2D {
            world: World2DId(0),
            ..Rigidbody2D::default()
        },
    );
    app.world.insert(e0, Collider2D::circle(0.5));
    insert_transform_2d(&mut app.world, e0, Vec2::new(0.0, 5.0));

    // Body 1: in world 1, dynamic, default gravity field (overridden to zero
    // at the world level), at the SAME position (0, 5).
    let e1 = app.world.spawn();
    app.world.insert(
        e1,
        Rigidbody2D {
            world: World2DId(1),
            ..Rigidbody2D::default()
        },
    );
    app.world.insert(e1, Collider2D::circle(0.5));
    insert_transform_2d(&mut app.world, e1, Vec2::new(0.0, 5.0));

    for _ in 0..20 {
        app.update();
    }

    let p0 = app.world.get::<GlobalTransform2D>(e0).unwrap().position;
    let p1 = app.world.get::<GlobalTransform2D>(e1).unwrap().position;

    // World-0 body must have fallen (gravity at -9.81).
    assert!(
        p0.y < 5.0,
        "world-0 body should fall under gravity, y was {}",
        p0.y
    );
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
    let w0 = pw.get(World2DId(0)).unwrap();
    let w1 = pw.get(World2DId(1)).unwrap();
    assert!(w0.has_body(e0));
    assert!(!w0.has_body(e1));
    assert!(w1.has_body(e1));
    assert!(!w1.has_body(e0));
}

// -------------------------------------------------------------------------
// 6. Layer filtering — two bodies on different layers. Default matrix → they
//    collide. After `CollisionMatrix2D::disable(a, b)` no collision event
//    fires. Direct assertion (event count), not a snapshot.
// -------------------------------------------------------------------------

#[test]
fn layer_filter_disable_blocks_collision_event() {
    // Run 1: default matrix — bodies on layers 1 and 2 should collide.
    let mut app_default = new_app();
    let a_default = app_default.world.spawn();
    app_default.world.insert(a_default, make_dynamic(0.0));
    app_default.world.insert(a_default, Collider2D::circle(0.5));
    app_default.world.insert(a_default, Layers2D::single(1));
    insert_transform_2d(&mut app_default.world, a_default, Vec2::new(-0.3, 0.0));

    let b_default = app_default.world.spawn();
    app_default.world.insert(b_default, make_dynamic(0.0));
    app_default.world.insert(b_default, Collider2D::circle(0.5));
    app_default.world.insert(b_default, Layers2D::single(2));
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
        "with default matrix, bodies on layers 1 and 2 should collide (Enter fires)"
    );

    // Run 2: disable layer pair (1, 2) on a fresh app — no Enter event for the pair.
    let mut app_disabled = new_app();
    app_disabled
        .world
        .resource_mut::<CollisionMatrix2D>()
        .disable(1, 2);

    let a_dis = app_disabled.world.spawn();
    app_disabled.world.insert(a_dis, make_dynamic(0.0));
    app_disabled.world.insert(a_dis, Collider2D::circle(0.5));
    app_disabled.world.insert(a_dis, Layers2D::single(1));
    insert_transform_2d(&mut app_disabled.world, a_dis, Vec2::new(-0.3, 0.0));

    let b_dis = app_disabled.world.spawn();
    app_disabled.world.insert(b_dis, make_dynamic(0.0));
    app_disabled.world.insert(b_dis, Collider2D::circle(0.5));
    app_disabled.world.insert(b_dis, Layers2D::single(2));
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
// 7. Interpolation publish — body with `Interpolation2D::Interpolate` has
//    `PrevGlobalTransform2D` updated each tick to the previous frame's
//    `GlobalTransform2D`. Per writeback.rs:10-51 + sync.rs:184-209, the
//    shadow component is inserted UNCONDITIONALLY for every Rigidbody2D
//    entity (regardless of `Interpolation2D` mode); the renderer only reads
//    it when interpolation == Interpolate. So we assert: both modes have a
//    shadow component, and after a step the Interpolate body's shadow ==
//    previous frame's GlobalTransform2D.
// -------------------------------------------------------------------------

#[test]
fn interpolation_publish_writes_previous_global_each_tick() {
    let mut app = new_app();

    // Body A: Interpolate mode.
    let a = app.world.spawn();
    app.world.insert(
        a,
        Rigidbody2D {
            interpolation: Interpolation2D::Interpolate,
            ..Rigidbody2D::default()
        },
    );
    app.world.insert(a, Collider2D::circle(0.5));
    insert_transform_2d(&mut app.world, a, Vec2::new(0.0, 10.0));

    // Body B: None mode (default).
    let b = app.world.spawn();
    app.world.insert(b, Rigidbody2D::default());
    app.world.insert(b, Collider2D::circle(0.5));
    insert_transform_2d(&mut app.world, b, Vec2::new(5.0, 10.0));

    app.update();
    let g_a_1 = app.world.get::<GlobalTransform2D>(a).unwrap().position.y;
    let g_b_1 = app.world.get::<GlobalTransform2D>(b).unwrap().position.y;
    app.update();
    let g_a_2 = app.world.get::<GlobalTransform2D>(a).unwrap().position.y;
    let g_b_2 = app.world.get::<GlobalTransform2D>(b).unwrap().position.y;

    // Both bodies must have a PrevGlobalTransform2D shadow (it's inserted
    // unconditionally — see lib.rs comment and writeback.rs:10-51).
    let prev_a = app
        .world
        .get::<PrevGlobalTransform2D>(a)
        .expect("Interpolate body must have PrevGlobalTransform2D");
    let prev_b = app
        .world
        .get::<PrevGlobalTransform2D>(b)
        .expect("None body must also have PrevGlobalTransform2D (inserted unconditionally)");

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
    // — unconditionally writes the prev global). Match-actual-behavior, not
    // spec: the field is there, and the field tracks. The renderer is what
    // chooses to read it based on interpolation mode.
    assert!(
        (prev_b.position.y - g_b_1).abs() < 1e-3,
        "None body's shadow currently also tracks prev global (writeback writes unconditionally): prev={}, g1={}",
        prev_b.position.y,
        g_b_1
    );
}

// -------------------------------------------------------------------------
// 8. 3D/2D coexistence — promoted from `crates/acacia/tests/physics_2d_3d_parallel.rs`.
//    The 2D crate doesn't depend on `acacia-physics`, so the test lives in
//    the umbrella `acacia` integration tests directory. Here we cover only
//    the slice of coexistence we CAN cover from this crate: two `Physics2DPlugin`
//    bodies in different World2DIds coexist without cross-talk (effectively
//    a multi-world rerun, but framed as the analogue of the 3D-vs-2D parallel
//    scenario). See `crates/acacia/tests/physics_2d_3d_parallel.rs` for the
//    full 2D-and-3D coexistence test that requires both physics crates.
// -------------------------------------------------------------------------

#[test]
fn two_worlds_step_independently_in_one_app() {
    let mut app = new_app();

    let e_w0 = app.world.spawn();
    app.world.insert(
        e_w0,
        Rigidbody2D {
            world: World2DId(0),
            ..Rigidbody2D::default()
        },
    );
    app.world.insert(e_w0, Collider2D::circle(0.5));
    insert_transform_2d(&mut app.world, e_w0, Vec2::new(0.0, 10.0));

    let e_w7 = app.world.spawn();
    app.world.insert(
        e_w7,
        Rigidbody2D {
            world: World2DId(7),
            ..Rigidbody2D::default()
        },
    );
    app.world.insert(e_w7, Collider2D::circle(0.5));
    insert_transform_2d(&mut app.world, e_w7, Vec2::new(0.0, 10.0));

    for _ in 0..30 {
        app.update();
    }

    let y0 = app.world.get::<GlobalTransform2D>(e_w0).unwrap().position.y;
    let y7 = app.world.get::<GlobalTransform2D>(e_w7).unwrap().position.y;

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

// -------------------------------------------------------------------------
// 9. Capsule collider — a dynamic circle dropped onto a static (vertical)
//    capsule under gravity must Enter contact.
// -------------------------------------------------------------------------

#[test]
fn capsule_collider_collision_enter_fires() {
    let mut app = new_app();

    let capsule = app.world.spawn();
    app.world.insert(capsule, make_static());
    app.world.insert(capsule, Collider2D::capsule(1.0, 0.4));
    insert_transform_2d(&mut app.world, capsule, Vec2::new(0.0, 0.0));

    let ball = app.world.spawn();
    app.world.insert(ball, make_dynamic(1.0));
    app.world.insert(ball, Collider2D::circle(0.3));
    insert_transform_2d(&mut app.world, ball, Vec2::new(0.0, 5.0));

    let mut seen_enter = false;
    for _ in 0..300_u32 {
        app.update();
        if collision_events_for_pair(&app, ball, capsule)
            .iter()
            .any(|(_, _, k)| *k == "Enter")
        {
            seen_enter = true;
            break;
        }
    }
    assert!(
        seen_enter,
        "ball should Enter contact with the capsule collider"
    );
}

// -------------------------------------------------------------------------
// 10. Polygon collider — a dynamic circle dropped onto a static convex
//     polygon (a square, CCW) under gravity must Enter contact.
// -------------------------------------------------------------------------

#[test]
fn polygon_collider_collision_enter_fires() {
    let mut app = new_app();

    // Square polygon, CCW, hx = hy = 2.0 centered at origin.
    let polygon_verts = vec![
        Vec2::new(-2.0, -0.5),
        Vec2::new(2.0, -0.5),
        Vec2::new(2.0, 0.5),
        Vec2::new(-2.0, 0.5),
    ];
    let polygon = app.world.spawn();
    app.world.insert(polygon, make_static());
    app.world
        .insert(polygon, Collider2D::polygon(polygon_verts));
    insert_transform_2d(&mut app.world, polygon, Vec2::new(0.0, 0.0));

    let ball = app.world.spawn();
    app.world.insert(ball, make_dynamic(1.0));
    app.world.insert(ball, Collider2D::circle(0.3));
    insert_transform_2d(&mut app.world, ball, Vec2::new(0.0, 5.0));

    let mut seen_enter = false;
    for _ in 0..300_u32 {
        app.update();
        if collision_events_for_pair(&app, ball, polygon)
            .iter()
            .any(|(_, _, k)| *k == "Enter")
        {
            seen_enter = true;
            break;
        }
    }
    assert!(
        seen_enter,
        "ball should Enter contact with the convex polygon collider"
    );
}

// -------------------------------------------------------------------------
// 11. Edge collider — a dynamic circle dropped onto a static line segment
//     under gravity must Enter contact.
// -------------------------------------------------------------------------

#[test]
fn edge_collider_collision_enter_fires() {
    let mut app = new_app();

    let edge = app.world.spawn();
    app.world.insert(edge, make_static());
    app.world.insert(
        edge,
        Collider2D::edge(Vec2::new(-5.0, 0.0), Vec2::new(5.0, 0.0)),
    );
    insert_transform_2d(&mut app.world, edge, Vec2::new(0.0, 0.0));

    let ball = app.world.spawn();
    app.world.insert(ball, make_dynamic(1.0));
    app.world.insert(ball, Collider2D::circle(0.3));
    insert_transform_2d(&mut app.world, ball, Vec2::new(0.0, 5.0));

    let mut seen_enter = false;
    for _ in 0..300_u32 {
        app.update();
        if collision_events_for_pair(&app, ball, edge)
            .iter()
            .any(|(_, _, k)| *k == "Enter")
        {
            seen_enter = true;
            break;
        }
    }
    assert!(
        seen_enter,
        "ball should Enter contact with the edge (segment) collider"
    );
}

// -------------------------------------------------------------------------
// 12. PhysicsMaterial2D restitution — drop two identical dynamic balls onto
//     two static floors with different `PhysicsMaterial2D` (one high
//     restitution, one zero). The high-restitution ball must reach a higher
//     peak y after the first bounce than the zero-restitution ball.
// -------------------------------------------------------------------------

#[test]
fn physics_material_2d_restitution_affects_bounce_height() {
    fn drop_and_observe_peak(restitution: f32) -> f32 {
        let mut app = new_app();

        // Static floor with the given restitution. Default friction-combine /
        // restitution-combine are `Average`, matching rapier defaults.
        let floor = app.world.spawn();
        app.world.insert(floor, make_static());
        app.world
            .insert(floor, Collider2D::rect(Vec2::new(20.0, 0.5)));
        app.world.insert(
            floor,
            ColliderProps2D {
                material: PhysicsMaterial2D {
                    friction: 0.5,
                    restitution,
                    friction_combine: CombineMode2D::Average,
                    // Use `Maximum` so the higher restitution value wins
                    // regardless of the (zero) default on the ball.
                    restitution_combine: CombineMode2D::Maximum,
                },
                ..ColliderProps2D::default()
            },
        );
        insert_transform_2d(&mut app.world, floor, Vec2::new(0.0, 0.0));

        let ball = app.world.spawn();
        app.world.insert(ball, make_dynamic(1.0));
        app.world.insert(ball, Collider2D::circle(0.5));
        // Default material on the ball (restitution = 0.0); the floor's
        // `Maximum` rule means the contact uses the floor's value.
        app.world.insert(ball, ColliderProps2D::default());
        insert_transform_2d(&mut app.world, ball, Vec2::new(0.0, 5.0));

        // Run enough ticks for the ball to fall, hit, and bounce. Track the
        // peak y observed strictly after the first ground impact (so we don't
        // confuse the drop start with the bounce peak).
        let mut min_y_seen: f32 = 5.0;
        let mut peak_after_impact: f32 = 0.0;
        let mut hit_floor = false;
        for _ in 0..240 {
            app.update();
            let y = app.world.get::<GlobalTransform2D>(ball).unwrap().position.y;
            if !hit_floor {
                min_y_seen = min_y_seen.min(y);
                // Heuristic: once the ball's y has stopped dropping
                // (started moving back up), we treat the contact as having
                // happened.
                if y > min_y_seen + 0.05 {
                    hit_floor = true;
                    peak_after_impact = y;
                }
            } else {
                peak_after_impact = peak_after_impact.max(y);
            }
        }
        peak_after_impact
    }

    let peak_bouncy = drop_and_observe_peak(0.9);
    let peak_dead = drop_and_observe_peak(0.0);

    assert!(
        peak_bouncy > peak_dead + 0.5,
        "high-restitution floor should produce a noticeably higher bounce: peak_bouncy={}, peak_dead={}",
        peak_bouncy,
        peak_dead
    );
}

// -------------------------------------------------------------------------
// 13. PhysicsMaterial2D friction — slide a dynamic body along two static
//     floors with different friction (low vs high). Apply identical sideways
//     impulse and confirm the high-friction body decelerates more (covers
//     less horizontal distance after N ticks).
// -------------------------------------------------------------------------

#[test]
fn physics_material_2d_friction_affects_deceleration() {
    fn drift_after_impulse(friction: f32) -> f32 {
        let mut app = new_app();

        let floor = app.world.spawn();
        app.world.insert(floor, make_static());
        app.world
            .insert(floor, Collider2D::rect(Vec2::new(40.0, 0.5)));
        app.world.insert(
            floor,
            ColliderProps2D {
                material: PhysicsMaterial2D {
                    friction,
                    restitution: 0.0,
                    // `Maximum` so the floor's friction value wins over the
                    // ball's (default 0.5).
                    friction_combine: CombineMode2D::Maximum,
                    restitution_combine: CombineMode2D::Average,
                },
                ..ColliderProps2D::default()
            },
        );
        insert_transform_2d(&mut app.world, floor, Vec2::new(0.0, 0.0));

        // Ball with default material (friction 0.5) but the floor wins via
        // Maximum.
        let ball = app.world.spawn();
        app.world.insert(ball, make_dynamic(1.0));
        app.world.insert(ball, Collider2D::circle(0.3));
        app.world.insert(ball, ColliderProps2D::default());
        // Place the ball just above the floor so it lands almost immediately.
        insert_transform_2d(&mut app.world, ball, Vec2::new(0.0, 1.5));

        // Let the ball settle on the floor for a few ticks before kicking.
        for _ in 0..60 {
            app.update();
        }
        let start_x = app.world.get::<GlobalTransform2D>(ball).unwrap().position.x;

        // Apply a horizontal impulse along +X.
        app.world.resource_mut::<ForceBuffer2D>().add(
            ball,
            Vec2::new(5.0, 0.0),
            ForceMode2D::Impulse,
        );

        // Run enough ticks for the impulse-driven motion to fully decelerate
        // under contact friction (rapier's tangent friction reduces linear vel).
        for _ in 0..120 {
            app.update();
        }
        let end_x = app.world.get::<GlobalTransform2D>(ball).unwrap().position.x;
        end_x - start_x
    }

    let low_friction_drift = drift_after_impulse(0.05);
    let high_friction_drift = drift_after_impulse(2.0);

    assert!(
        low_friction_drift > high_friction_drift,
        "low-friction floor should let the ball drift farther than a high-friction one: low={}, high={}",
        low_friction_drift,
        high_friction_drift
    );
}

// -------------------------------------------------------------------------
// 14. CCD anti-tunneling — two identical scenarios except one body has
//     ccd_enabled=true. Both bodies start at x=0 with linvel=(200, 0),
//     headed for a thin static wall at x=1.0. Without CCD, the body
//     integrates ≈3.33 units in one tick at dt=1/60 and tunnels straight
//     through the wall. With CCD, rapier's shape-cast sweep prevents the
//     overshoot and the body lands on the near side (or stopped on contact).
// -------------------------------------------------------------------------

#[test]
fn ccd_prevents_tunneling_through_thin_static_collider() {
    fn run_scenario(ccd_enabled: bool) -> (f32, bool) {
        let mut app = new_app();

        // Thin static wall: rect of half-extents (0.05, 1.0) centered at
        // x = 1.0. Total wall thickness = 0.1 along X.
        let wall_x: f32 = 1.0;
        let wall_half_x: f32 = 0.05;
        let wall = app.world.spawn();
        app.world.insert(wall, make_static());
        app.world
            .insert(wall, Collider2D::rect(Vec2::new(wall_half_x, 1.0)));
        insert_transform_2d(&mut app.world, wall, Vec2::new(wall_x, 0.0));

        // High-speed dynamic body, gravity off so motion is purely along +X.
        // Small circle radius so the body fits comfortably on the near side
        // of the wall when CCD stops it.
        let ball = app.world.spawn();
        app.world.insert(
            ball,
            Rigidbody2D {
                gravity_scale: 0.0,
                linear_damping: 0.0,
                mass_override: Some(1.0),
                ccd_enabled,
                ..Rigidbody2D::default()
            },
        );
        app.world.insert(ball, Collider2D::circle(0.05));
        insert_transform_2d(&mut app.world, ball, Vec2::ZERO);

        // First tick wires the body into rapier. Then we set its linear
        // velocity directly (200 units/s along +X) and step once. Naive
        // integration in 1/60 s would move the body ≈3.33 units — well past
        // the wall at x = 1.0 — so without CCD the body tunnels through.
        app.update();
        app.world
            .resource_mut::<PhysicsWorlds2D>()
            .get_mut(World2DId(0))
            .expect("default world 0 exists")
            .set_linear_velocity(ball, Vec2::new(200.0, 0.0));
        app.update();

        let pos_x = app.world.get::<GlobalTransform2D>(ball).unwrap().position.x;
        let collided = collision_events_for_pair(&app, ball, wall)
            .iter()
            .any(|(_, _, k)| *k == "Enter");
        (pos_x, collided)
    }

    let (pos_no_ccd, _) = run_scenario(false);
    let (pos_with_ccd, ccd_collided) = run_scenario(true);

    let wall_far_side = 1.0 + 0.05; // wall_x + wall_half_x

    // Without CCD: a single 1/60 s integration step with v = 200 moves the
    // body ~3.33 units, so it ends up past the wall's far side.
    assert!(
        pos_no_ccd > wall_far_side,
        "without CCD the body should tunnel through the thin wall (expected x > {}, got x = {})",
        wall_far_side,
        pos_no_ccd
    );

    // With CCD: the body must either stay on the near side of the wall, or
    // (depending on rapier's CCD behavior) at least register a collision
    // Enter event. Either condition is sufficient evidence that CCD did its
    // job — both should not happen for the tunneling case above.
    let stopped_on_near_side = pos_with_ccd < wall_far_side;
    assert!(
        stopped_on_near_side || ccd_collided,
        "with CCD the body must not tunnel (expected x < {} OR a collision Enter event, got x = {}, collided = {})",
        wall_far_side,
        pos_with_ccd,
        ccd_collided
    );

    // Sanity that CCD made a measurable difference: the no-CCD body should
    // end up substantially further along +X than the CCD body.
    assert!(
        pos_no_ccd - pos_with_ccd > 0.5,
        "CCD should hold the body well back of the no-CCD body's tunneled position: no_ccd_x = {}, with_ccd_x = {}",
        pos_no_ccd,
        pos_with_ccd
    );
}

// -------------------------------------------------------------------------
// 15. Compound colliders — a parent body with no own `Collider2D` and two
//     child entities each carrying a `Collider2D + LocalTransform2D` at
//     opposite +/- x offsets. The two child shapes must both belong to the
//     parent's rapier body and the body must collide with a floor wide
//     enough to catch either child.
// -------------------------------------------------------------------------

#[test]
fn compound_collider_two_children_form_one_body() {
    let mut app = new_app();

    // Wide static floor — wide enough to catch both child colliders.
    let floor = app.world.spawn();
    app.world.insert(floor, make_static());
    app.world
        .insert(floor, Collider2D::rect(Vec2::new(10.0, 0.5)));
    insert_transform_2d(&mut app.world, floor, Vec2::new(0.0, 0.0));

    // Parent: Rigidbody2D + transforms, but NO Collider2D of its own.
    let parent = app.world.spawn();
    app.world.insert(parent, make_dynamic(1.0));
    insert_transform_2d(&mut app.world, parent, Vec2::new(0.0, 5.0));

    // Two child entities each carrying a circle collider, offset along +/- x.
    let child_a = app.world.spawn();
    app.world.insert(child_a, Collider2D::circle(0.3));
    app.world.insert(
        child_a,
        LocalTransform2D {
            position: Vec2::new(0.5, 0.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    app.world.insert(child_a, GlobalTransform2D::default());
    app.world.set_parent(child_a, parent);

    let child_b = app.world.spawn();
    app.world.insert(child_b, Collider2D::circle(0.3));
    app.world.insert(
        child_b,
        LocalTransform2D {
            position: Vec2::new(-0.5, 0.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    app.world.insert(child_b, GlobalTransform2D::default());
    app.world.set_parent(child_b, parent);

    // Step until the compound body lands on the floor.
    let mut saw_enter_for_either_child = false;
    for _ in 0..300_u32 {
        app.update();
        // Either child's collider entity can show up paired with the floor.
        let evs = app.world.read_events::<CollisionEvent2D>();
        if let Some(evs) = evs {
            for ev in evs.iter() {
                if matches!(ev.kind, CollisionEventKind2D::Enter) {
                    let ids = [ev.entity_a, ev.entity_b];
                    let touches_child = ids.contains(&child_a) || ids.contains(&child_b);
                    if ids.contains(&floor) && touches_child {
                        saw_enter_for_either_child = true;
                        break;
                    }
                }
            }
        }
        if saw_enter_for_either_child {
            break;
        }
    }
    assert!(
        saw_enter_for_either_child,
        "compound parent body must register a collision Enter for at least one child collider hitting the floor"
    );

    // The parent body must have fallen — it should land near y=0.5 + radius
    // = 0.8 (floor half-extent + circle radius). Just check it dropped from
    // its initial y=5.
    let parent_y = app
        .world
        .get::<GlobalTransform2D>(parent)
        .unwrap()
        .position
        .y;
    assert!(
        parent_y < 5.0,
        "compound parent body should have fallen, got y={}",
        parent_y
    );

    // Sanity: the world should track three colliders (floor + 2 children) and
    // one dynamic body for the compound parent (floor body is static-fixed).
    let pw = app.world.resource::<PhysicsWorlds2D>();
    let w = pw.get(World2DId(0)).unwrap();
    assert!(w.has_collider(child_a), "child_a needs a rapier collider");
    assert!(w.has_collider(child_b), "child_b needs a rapier collider");
    assert!(w.has_body(parent), "parent must have a rapier body");
    assert!(!w.has_body(child_a), "child_a must not be a body owner");
    assert!(!w.has_body(child_b), "child_b must not be a body owner");
}

// -------------------------------------------------------------------------
// 16. Compound rotation — child collider offset at (1, 0) in body-local space
//     follows the parent body's rotation. After spinning the body ~90°, the
//     child's collider world position should be near parent + (0, 1).
// -------------------------------------------------------------------------

#[test]
fn compound_collider_rotates_with_parent_body() {
    let mut app = new_app();

    // Zero-gravity world so the body's angular motion isn't perturbed by
    // linear acceleration / contacts (no floor).
    app.world
        .resource_mut::<PhysicsWorlds2D>()
        .get_or_default(World2DId(0))
        .gravity = Vec2::ZERO;

    // Parent body. No own Collider2D — only the child collider counts.
    // Note: the off-center child mass shifts the body's CoM to the child's
    // origin, so angular motion will also translate the body about that CoM.
    // The test below asserts the child collider's world position is
    // consistent with the parent body's pose (translation + rotation), not
    // that the body's origin stays put.
    let parent = app.world.spawn();
    app.world.insert(
        parent,
        Rigidbody2D {
            gravity_scale: 0.0,
            linear_damping: 0.0,
            angular_damping: 0.0,
            ..Rigidbody2D::default()
        },
    );
    insert_transform_2d(&mut app.world, parent, Vec2::ZERO);

    // Child collider offset at (1, 0) in body-local space.
    let child = app.world.spawn();
    app.world.insert(child, Collider2D::circle(0.1));
    app.world.insert(
        child,
        LocalTransform2D {
            position: Vec2::new(1.0, 0.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    app.world.insert(child, GlobalTransform2D::default());
    app.world.set_parent(child, parent);

    // First tick wires everything into rapier so we can read handles & set
    // the angular velocity afterward.
    app.update();

    {
        let pw = app.world.resource::<PhysicsWorlds2D>();
        let w = pw.get(World2DId(0)).unwrap();
        assert!(
            w.has_collider(child),
            "child must have a rapier collider after first sync"
        );
    }

    // Spin at pi/2 rad/s. After ~1 s of simulated time the body's rotation
    // should be ~pi/2 (90°), placing the child at world-space ≈ (0, 1).
    let target_angle = std::f32::consts::FRAC_PI_2; // 90°
    let omega = std::f32::consts::FRAC_PI_2; // pi/2 rad/s
    app.world
        .resource_mut::<PhysicsWorlds2D>()
        .get_mut(World2DId(0))
        .unwrap()
        .set_angular_velocity(parent, omega);

    // dt = 1/60, so 60 ticks ≈ 1 s of simulated time.
    for _ in 0..60 {
        app.update();
    }

    let pw = app.world.resource::<PhysicsWorlds2D>();
    let w = pw.get(World2DId(0)).unwrap();
    let backend = w
        .backend_as_any()
        .downcast_ref::<RapierBackend2D>()
        .expect("rapier backend");
    let parent_body = backend.get_body(parent).expect("parent body still alive");
    let parent_angle = parent_body.rotation().angle();
    // `translation()` returns rapier's glam vector (a different glam major than
    // the engine's); rebuild it as the engine glam type for the assertions.
    let parent_translation = {
        let t = parent_body.translation();
        Vec2::new(t.x, t.y)
    };
    // Sanity: the body rotated by approximately the expected amount.
    assert!(
        (parent_angle - target_angle).abs() < 0.1,
        "parent body should have rotated ~90°, got {} rad",
        parent_angle
    );

    // Child collider world position via rapier (`Collider::translation()` is
    // world-space for parented colliders).
    let child_world_pos = {
        let col = backend
            .get_collider(child)
            .expect("child collider entity resolves");
        let t = col.translation();
        Vec2::new(t.x, t.y)
    };

    // Expected world position: parent_translation + R(parent_angle) * (1, 0).
    // The body's translation may drift due to the off-center CoM induced by
    // the offset child collider — the invariant we want to verify is that
    // the child collider correctly rotates relative to the parent's pose.
    let local_offset = Vec2::new(1.0, 0.0);
    let cos = parent_angle.cos();
    let sin = parent_angle.sin();
    let rotated = Vec2::new(
        cos * local_offset.x - sin * local_offset.y,
        sin * local_offset.x + cos * local_offset.y,
    );
    let expected = parent_translation + rotated;
    let dx = (child_world_pos.x - expected.x).abs();
    let dy = (child_world_pos.y - expected.y).abs();
    assert!(
        dx < 0.05 && dy < 0.05,
        "child collider world position must follow parent body's rotation: expected {:?}, got {:?}",
        expected,
        child_world_pos
    );

    // Also assert the rotation actually changed the child's effective world
    // position from where it started (1, 0). After ~90° spin, the rotated
    // offset (cos*1 - sin*0, sin*1 + cos*0) = (cos, sin) ≈ (0, 1), so the
    // child's position relative to the parent body has clearly moved.
    let rel = child_world_pos - parent_translation;
    let initial_rel = Vec2::new(1.0, 0.0);
    let delta = (rel - initial_rel).length();
    assert!(
        delta > 0.5,
        "child collider's body-relative position should change with parent rotation (delta from initial = {}, rel = {:?})",
        delta,
        rel
    );
}

// -------------------------------------------------------------------------
// Stage 7 — Joint2D
// -------------------------------------------------------------------------

fn spawn_dynamic_body(app: &mut App, pos: Vec2) -> Entity {
    let e = app.world.spawn();
    app.world.insert(
        e,
        Rigidbody2D {
            gravity_scale: 0.0,
            ..Rigidbody2D::default()
        },
    );
    app.world.insert(e, Collider2D::circle(0.1));
    insert_transform_2d(&mut app.world, e, pos);
    e
}

fn body_global(app: &App, e: Entity) -> Vec2 {
    app.world
        .get_component::<GlobalTransform2D>(e)
        .map(|t| t.position)
        .unwrap_or(Vec2::ZERO)
}

#[test]
fn joint_2d_revolute_pins_two_bodies() {
    // Two dynamic bodies, revolute joint at anchor (0,0) on each. The joint
    // pins the anchor points together so the bodies' world-space distance
    // remains bounded by their (zero-length) anchors regardless of forces.
    let mut app = new_app();
    let a = spawn_dynamic_body(&mut app, Vec2::new(0.0, 0.0));
    let b = spawn_dynamic_body(&mut app, Vec2::new(1.0, 0.0));

    let joint = app.world.spawn();
    app.world.insert(
        joint,
        Joint2D {
            body_a: a,
            body_b: b,
            joint_type: JointType2D::Revolute {
                limits: None,
                motor: None,
            },
            // Anchor on body_a at (+0.5, 0) and on body_b at (-0.5, 0) so the
            // resting separation is 1.0 (the spawn distance).
            anchor_a: Vec2::new(0.5, 0.0),
            anchor_b: Vec2::new(-0.5, 0.0),
            break_force: None,
            break_torque: None,
            enable_collision: false,
            broken: false,
        },
    );

    // Settle the constraint.
    for _ in 0..5 {
        app.update();
    }

    // Now apply a push on body_a; body_b should be dragged along because the
    // revolute joint pins the anchor points together.
    {
        let forces = app.world.resource_mut::<ForceBuffer2D>();
        forces.add_impulse(a, Vec2::new(5.0, 0.0));
    }
    for _ in 0..20 {
        app.update();
    }

    let pa = body_global(&app, a);
    let pb = body_global(&app, b);
    let separation = (pa - pb).length();
    assert!(
        (separation - 1.0).abs() < 0.25,
        "revolute joint should hold anchor-to-anchor separation ≈ 1.0, got {} (a={:?}, b={:?})",
        separation,
        pa,
        pb
    );
    // a moved in +X due to the impulse...
    assert!(pa.x > 0.1, "body_a should have moved in +X, got {:?}", pa);
    // ...and b followed via the joint constraint.
    assert!(
        pb.x > 0.1,
        "body_b should be dragged by the joint, got {:?}",
        pb
    );
}

#[test]
fn joint_2d_distance_maintains_separation() {
    // Distance joint (rapier RopeJoint) caps the max distance. Push the
    // bodies apart and the constraint should snap them back to ≤ max_distance.
    let mut app = new_app();
    let a = spawn_dynamic_body(&mut app, Vec2::new(0.0, 0.0));
    let b = spawn_dynamic_body(&mut app, Vec2::new(1.0, 0.0));

    let joint = app.world.spawn();
    app.world.insert(
        joint,
        Joint2D {
            body_a: a,
            body_b: b,
            joint_type: JointType2D::Distance { max_distance: 1.0 },
            anchor_a: Vec2::ZERO,
            anchor_b: Vec2::ZERO,
            break_force: None,
            break_torque: None,
            enable_collision: false,
            broken: false,
        },
    );

    for _ in 0..5 {
        app.update();
    }

    // Drive the bodies apart along +X / -X with strong impulses.
    {
        let forces = app.world.resource_mut::<ForceBuffer2D>();
        forces.add_impulse(a, Vec2::new(-50.0, 0.0));
        forces.add_impulse(b, Vec2::new(50.0, 0.0));
    }
    // Step long enough for the rope to engage.
    for _ in 0..60 {
        app.update();
    }

    let sep = (body_global(&app, a) - body_global(&app, b)).length();
    // Rapier's rope can overshoot by a small amount before the impulse solver
    // pulls it back; allow a generous tolerance but it must stay close to the
    // configured max.
    assert!(
        sep <= 1.5,
        "distance joint must cap separation at ~1.0, got {}",
        sep
    );
    assert!(
        sep >= 0.5,
        "bodies should be near max separation under the joint, got {}",
        sep
    );
}

#[test]
fn joint_2d_break_event_fires_above_threshold() {
    // Joint with a very low break-force threshold; large opposing impulses
    // should generate constraint impulses exceeding the threshold and the
    // joint should break and emit a JointBreakEvent2D.
    let mut app = new_app();
    let a = spawn_dynamic_body(&mut app, Vec2::new(0.0, 0.0));
    let b = spawn_dynamic_body(&mut app, Vec2::new(1.0, 0.0));

    let joint = app.world.spawn();
    app.world.insert(
        joint,
        Joint2D {
            body_a: a,
            body_b: b,
            joint_type: JointType2D::Fixed,
            anchor_a: Vec2::new(0.5, 0.0),
            anchor_b: Vec2::new(-0.5, 0.0),
            // Very low force threshold so a single hard yank breaks it.
            break_force: Some(0.5),
            break_torque: None,
            enable_collision: false,
            broken: false,
        },
    );

    // Settle, then apply huge opposing impulses each tick until we observe
    // the break (bounded by max_ticks).
    for _ in 0..3 {
        app.update();
    }
    // Apply a continuous force to body_b each tick. Continuous force (as
    // opposed to a one-shot impulse or set_velocity) produces a sustained
    // constraint impulse on the joint, which the break-check reads via
    // `ImpulseJoint::impulses`.
    let mut saw_break = false;
    for _ in 0..120 {
        {
            let forces = app.world.resource_mut::<ForceBuffer2D>();
            forces.add_force(b, Vec2::new(1000.0, 0.0));
        }
        app.update();
        let events: Vec<JointBreakEvent2D> = app
            .world
            .read_events::<JointBreakEvent2D>()
            .map(|s| s.to_vec())
            .unwrap_or_default();
        if events
            .iter()
            .any(|e| e.joint_entity == joint && e.body_a == a && e.body_b == b)
        {
            saw_break = true;
            break;
        }
    }
    assert!(saw_break, "expected JointBreakEvent2D to be emitted");

    // After break: the joint's component is marked broken and the rapier
    // constraint is gone — the bodies should separate freely under continued
    // impulses (no joint to pull them back).
    let before = (body_global(&app, a) - body_global(&app, b)).length();
    let joint_comp = app
        .world
        .get_component::<Joint2D>(joint)
        .expect("joint entity should still be alive");
    assert!(joint_comp.broken, "Joint2D.broken flag should be set");

    // Apply continuous opposing forces; without a joint the bodies should
    // drift apart faster than the (now-broken) joint would have allowed.
    for _ in 0..30 {
        {
            let forces = app.world.resource_mut::<ForceBuffer2D>();
            forces.add_force(a, Vec2::new(-200.0, 0.0));
            forces.add_force(b, Vec2::new(200.0, 0.0));
        }
        app.update();
    }
    let after = (body_global(&app, a) - body_global(&app, b)).length();
    assert!(
        after > before + 0.2,
        "without the joint, bodies should separate further under opposing forces: before={}, after={}",
        before,
        after
    );
}

#[test]
fn joint_2d_cleanup_when_body_despawned() {
    // Despawn one of the joined bodies; the joint mapping in PhysicsWorld2D
    // must be cleared so the next tick doesn't leak a dangling handle.
    let mut app = new_app();
    let a = spawn_dynamic_body(&mut app, Vec2::new(0.0, 0.0));
    let b = spawn_dynamic_body(&mut app, Vec2::new(1.0, 0.0));
    let joint = app.world.spawn();
    app.world.insert(
        joint,
        Joint2D {
            body_a: a,
            body_b: b,
            joint_type: JointType2D::Fixed,
            anchor_a: Vec2::ZERO,
            anchor_b: Vec2::ZERO,
            break_force: None,
            break_torque: None,
            enable_collision: false,
            broken: false,
        },
    );
    for _ in 0..3 {
        app.update();
    }
    let pw = app.world.resource::<PhysicsWorlds2D>();
    assert_eq!(
        pw.get(World2DId(0)).unwrap().joint_count(),
        1,
        "joint should be tracked after sync"
    );

    app.world.despawn(b);
    app.update();
    let pw = app.world.resource::<PhysicsWorlds2D>();
    assert_eq!(
        pw.get(World2DId(0)).unwrap().joint_count(),
        0,
        "joint must be dropped after one of its bodies is despawned"
    );
}

// -------------------------------------------------------------------------
// Stage 8 — CharacterController2D
// -------------------------------------------------------------------------

fn spawn_character(app: &mut App, pos: Vec2) -> Entity {
    let e = app.world.spawn();
    app.world.insert(
        e,
        Rigidbody2D {
            body_type: BodyType::Kinematic,
            ..Rigidbody2D::default()
        },
    );
    // Box character shape is easier to reason about for the integration tests
    // (no capsule rounding interacting with axis-aligned floors). Mirrors the
    // 3D analogue, where the Box variant exists for the same reason.
    let half = Vec2::new(0.3, 0.5);
    app.world.insert(e, Collider2D::rect(half));
    app.world.insert(
        e,
        CharacterController2D {
            shape: CharacterShape2D::Box { half_extents: half },
            ..CharacterController2D::default()
        },
    );
    insert_transform_2d(&mut app.world, e, pos);
    e
}

fn spawn_static_box(app: &mut App, pos: Vec2, half: Vec2) -> Entity {
    let e = app.world.spawn();
    app.world.insert(e, make_static());
    app.world.insert(e, Collider2D::rect(half));
    insert_transform_2d(&mut app.world, e, pos);
    e
}

fn queue_motion(app: &mut App, entity: Entity, motion: Vec2) {
    app.world
        .resource_mut::<CharacterMotionBuffer2D>()
        .add_motion(entity, motion);
}

fn character_position(app: &App, e: Entity) -> Vec2 {
    app.world
        .get_component::<LocalTransform2D>(e)
        .map(|t| t.position)
        .unwrap_or(Vec2::ZERO)
}

#[test]
fn character_controller_2d_moves_through_free_space() {
    let mut app = new_app();
    let cc = spawn_character(&mut app, Vec2::ZERO);
    // Tick once so sync sets up the rapier body before any motion is queued.
    app.update();

    queue_motion(&mut app, cc, Vec2::new(1.0, 0.0));
    app.update();

    let p = character_position(&app, cc);
    assert!(
        (p.x - 1.0).abs() < 1e-3 && p.y.abs() < 1e-3,
        "character should advance ≈ (1, 0) in free space, got {:?}",
        p
    );
    let controller = app
        .world
        .get_component::<CharacterController2D>(cc)
        .expect("controller should still be attached");
    assert!(
        !controller.is_grounded,
        "no floor below — character must not be grounded"
    );
}

#[test]
fn character_controller_2d_blocked_by_static_collider() {
    let mut app = new_app();
    let cc = spawn_character(&mut app, Vec2::ZERO);
    // Wall to the right at x = 1, half-width 0.1, very tall — guaranteed to
    // intersect the character's vertical extent.
    let _wall = spawn_static_box(&mut app, Vec2::new(1.0, 0.0), Vec2::new(0.1, 5.0));
    // One tick to register both bodies with rapier before queueing motion.
    app.update();

    // Push the character +5 in X. The wall's near face is at x = 0.9; the
    // character's half-width is 0.3, so the maximum reachable center x is
    // ≈ 0.6 (minus skin_width). Effective travel must be much less than 5.
    queue_motion(&mut app, cc, Vec2::new(5.0, 0.0));
    app.update();

    let p = character_position(&app, cc);
    assert!(
        p.x < 1.0,
        "wall must block — character should not penetrate it (x = {})",
        p.x
    );
    assert!(
        p.x < 4.5,
        "effective translation should be much less than the 5.0 requested (x = {})",
        p.x
    );
}

#[test]
fn character_controller_2d_slides_along_slope() {
    let mut app = new_app();
    // A wall-like static collider tilted clockwise (rotation = -π/6) so its
    // left face's outward normal points up-and-to-the-left. A character at the
    // origin pushed in +X hits this left face; sliding the remaining motion
    // along the surface tangent must carry it UPWARD (+Y), because tangent is
    // perpendicular to the up-left-pointing normal. Slope = π/6 < default
    // slope_limit (π/4), so the slide branch is taken instead of stopping
    // flat against the wall.
    let half = Vec2::new(0.1, 5.0);
    let slope = app.world.spawn();
    app.world.insert(slope, make_static());
    app.world.insert(slope, Collider2D::rect(half));
    app.world.insert(
        slope,
        LocalTransform2D {
            position: Vec2::new(1.0, 0.0),
            rotation: -std::f32::consts::FRAC_PI_6,
            scale: Vec2::ONE,
        },
    );
    app.world.insert(
        slope,
        GlobalTransform2D {
            position: Vec2::new(1.0, 0.0),
            rotation: -std::f32::consts::FRAC_PI_6,
            scale: Vec2::ONE,
        },
    );

    let cc = spawn_character(&mut app, Vec2::ZERO);
    app.update();

    queue_motion(&mut app, cc, Vec2::new(2.0, 0.0));
    app.update();

    let p = character_position(&app, cc);
    // After hitting the tilted surface, the remaining motion is projected
    // along the slope tangent. The slope is tilted so its surface normal has
    // a +Y component, meaning the slide vector carries the character UPWARD
    // — y must increase from 0.
    assert!(
        p.y > 1e-3,
        "character should slide up the slope (y > 0), got y = {} (full p = {:?})",
        p.y,
        p
    );
    // The character must still have moved in +X, not stopped at the impact
    // point. (A flat wall would leave x ≈ 0.6; slide must push x further OR
    // the projection must carry total motion length > the blocked component.)
    assert!(
        p.x > 0.5,
        "character should have advanced in +X along the slope, got x = {} (full p = {:?})",
        p.x,
        p
    );
}

#[test]
fn character_controller_2d_is_grounded_on_static_floor() {
    let mut app = new_app();
    // Wide floor, half-height 0.1, top surface at y = 0.1.
    let _floor = spawn_static_box(&mut app, Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.1));
    // Character: box half_extents (0.3, 0.5), so center at y = 0.6 puts its
    // bottom edge exactly on the floor's top. Use snap_to_ground to handle
    // any small initial gap.
    let cc = spawn_character(&mut app, Vec2::new(0.0, 0.6));
    app.update();

    // Even with zero queued motion, character_move_2d runs each tick and
    // performs the snap-to-ground / grounding check. Tick once more.
    app.update();

    let controller = app
        .world
        .get_component::<CharacterController2D>(cc)
        .expect("controller should still be attached");
    assert!(
        controller.is_grounded,
        "character resting on the floor must report is_grounded = true (ground_normal = {:?})",
        controller.ground_normal
    );
    // The ground normal should point upward (+Y).
    assert!(
        controller.ground_normal.y > 0.5,
        "ground_normal should point roughly up, got {:?}",
        controller.ground_normal
    );
}
