// -------------------------------------------------------------------
// Extension 1 — Simulate(dt)
// -------------------------------------------------------------------

#[test]
fn simulate_skips_step_when_mode_is_script() {
    let mut app = make_app();
    let e = spawn_dynamic(&mut app, Vector2::new(0.0, 10.0));

    // Switch to Script mode AFTER the body is registered.
    app.world.resource_mut::<PhysicsSettings2D>().simulation_mode = SimulationMode::Script;

    for _ in 0..10 {
        app.update();
    }
    let p = body_pos(&app, e);
    assert!((p.y - 10.0).abs() < 1e-3, "engine driver shouldn't step in Script mode");

    for _ in 0..5 {
        app.physics_2d_simulate(0.016);
    }
    assert!(body_pos(&app, e).y < 10.0, "manual simulate should advance physics");
}

#[test]
fn simulate_warns_and_no_ops_in_fixed_update_mode() {
    let mut app = make_app();
    let e = spawn_dynamic(&mut app, Vector2::new(0.0, 10.0));
    let initial = body_pos(&app, e).y;
    // Default mode is FixedUpdate.
    app.physics_2d_simulate(0.016);
    let after = body_pos(&app, e).y;
    assert!((after - initial).abs() < 1e-6, "guarded helper must not step");
}

#[test]
fn simulate_with_variable_dt_scales_motion() {
    // Two independent apps in Script mode. Each gets an identical impulse,
    // then a single simulate step. The one stepped at 4× dt should travel
    // ~4× as far (displacement is linear in dt for constant velocity).
    let mut app_small = make_app();
    app_small.add_resource(FixedTimestep::with_fixed_delta(0.1));
    app_small.world.resource_mut::<PhysicsSettings2D>().simulation_mode = SimulationMode::Script;
    let e_small = app_small.world.spawn();
    app_small
        .world
        .insert(e_small, Rigidbody2D::default().with_gravity_scale(0.0).unwrap());
    app_small.world.insert(e_small, circle(0.5));
    app_small.world.insert(e_small, local(Vector2::ZERO));
    app_small.world.insert(e_small, global(Vector2::ZERO));
    app_small
        .world
        .resource_mut::<ForceBuffer2D>()
        .add_impulse(e_small, Vector2::new(10.0, 0.0));
    app_small.physics_2d_simulate(0.008);
    let dx_small = body_pos(&app_small, e_small).x;

    let mut app_large = make_app();
    app_large.add_resource(FixedTimestep::with_fixed_delta(0.1));
    app_large.world.resource_mut::<PhysicsSettings2D>().simulation_mode = SimulationMode::Script;
    let e_large = app_large.world.spawn();
    app_large
        .world
        .insert(e_large, Rigidbody2D::default().with_gravity_scale(0.0).unwrap());
    app_large.world.insert(e_large, circle(0.5));
    app_large.world.insert(e_large, local(Vector2::ZERO));
    app_large.world.insert(e_large, global(Vector2::ZERO));
    app_large
        .world
        .resource_mut::<ForceBuffer2D>()
        .add_impulse(e_large, Vector2::new(10.0, 0.0));
    app_large.physics_2d_simulate(0.032);
    let dx_large = body_pos(&app_large, e_large).x;

    let ratio = dx_large / dx_small.max(1e-6);
    assert!(
        (3.6..=4.4).contains(&ratio),
        "displacement ratio should be ≈ 4 (dt ratio), got {} (small={}, large={})",
        ratio,
        dx_small,
        dx_large
    );
}

#[test]
fn engine_drives_simulation_in_fixed_update_mode() {
    // Default mode is FixedUpdate. update() must advance physics — confirms
    // the simulate-helper mode-guard doesn't block the scheduled step.
    let mut app = make_app();
    assert_eq!(
        app.world.resource::<PhysicsSettings2D>().simulation_mode,
        SimulationMode::FixedUpdate
    );
    let e = spawn_dynamic(&mut app, Vector2::new(0.0, 10.0));
    for _ in 0..10 {
        app.update();
    }
    assert!(body_pos(&app, e).y < 10.0, "engine must drive physics");
}

#[test]
fn fixed_update_uses_the_authoritative_clock_for_one_second() {
    let mut app = make_app();
    app.add_resource(FixedTimestep {
        fixed_delta_secs: DEFAULT_FIXED_DELTA_SECS,
        delta_secs: DEFAULT_FIXED_DELTA_SECS,
        max_iterations: 1,
        ..FixedTimestep::new()
    });
    app.world.resource_mut::<PhysicsSettings2D>().fixed_timestep = 1.0 / 120.0;

    let entity = app.world.spawn();
    app.world.insert(entity, Rigidbody2D::default().with_gravity_scale(0.0).unwrap());
    app.world.insert(entity, circle(0.5));
    app.world.insert(entity, local(Vector2::ZERO));
    app.world.insert(entity, global(Vector2::ZERO));

    app.update();
    app.world
        .resource_mut::<PhysicsWorlds2D>()
        .get_mut(WorldId2D(0))
        .expect("the default 2D world should exist")
        .set_linear_velocity(entity, Vector2::UNIT_X);

    for _ in 0..60 {
        app.update();
    }

    let worlds = app.world.resource::<PhysicsWorlds2D>();
    let world = worlds
        .get(WorldId2D(0))
        .expect("the default 2D world should remain available");
    let simulated_x = body_pos(&app, entity).x;
    assert!(
        (simulated_x - 1.0).abs() < 1e-3,
        "60 canonical ticks should simulate one second, got x={simulated_x}"
    );
    let backend = world
        .backend_as_any()
        .downcast_ref::<RapierBackend2D>()
        .expect("the default world should use the Rapier backend");
    assert_eq!(backend.core.integration_parameters.dt, DEFAULT_FIXED_DELTA_SECS);
}

// -------------------------------------------------------------------
// Extension 2 — Multi-world
// -------------------------------------------------------------------

#[test]
fn multi_world_lazy_creation() {
    let mut app = make_app();
    assert!(app.world.resource::<PhysicsWorlds2D>().contains(WorldId2D(0)));
    assert!(!app.world.resource::<PhysicsWorlds2D>().contains(WorldId2D(7)));

    let e = app.world.spawn();
    app.world.insert(e, Rigidbody2D::default().with_world_id(7));
    app.world.insert(e, local(Vector2::ZERO));
    app.world.insert(e, global(Vector2::ZERO));
    app.update();
    assert!(app.world.resource::<PhysicsWorlds2D>().contains(WorldId2D(7)));
}

#[test]
fn worlds_isolate_simulation() {
    let mut app = make_app();
    // Pre-create world 1 with zero gravity BEFORE the first sync so its
    // body never gains velocity from default gravity.
    app.world
        .resource_mut::<PhysicsWorlds2D>()
        .get_or_default(WorldId2D(1))
        .gravity = Vector2::ZERO;

    let e0 = spawn_dynamic(&mut app, Vector2::new(0.0, 10.0));
    let e1 = app.world.spawn();
    app.world.insert(e1, Rigidbody2D::default().with_world_id(1));
    app.world.insert(e1, circle(0.5));
    app.world.insert(e1, local(Vector2::new(0.0, 10.0)));
    app.world.insert(e1, global(Vector2::new(0.0, 10.0)));

    for _ in 0..10 {
        app.update();
    }
    assert!(body_pos(&app, e0).y < 10.0, "world 0 should fall");
    assert!(
        (body_pos(&app, e1).y - 10.0).abs() < 1e-3,
        "world 1 should stay (gravity zeroed), y was {}",
        body_pos(&app, e1).y
    );
}

#[test]
fn runtime_gravity_change_does_not_affect_existing_world() {
    let mut app = make_app();
    let original = app
        .world
        .resource::<PhysicsWorlds2D>()
        .get(WorldId2D(0))
        .unwrap()
        .gravity;
    app.world.resource_mut::<PhysicsSettings2D>().gravity = Vector2::new(0.0, -1.0);
    let after = app
        .world
        .resource::<PhysicsWorlds2D>()
        .get(WorldId2D(0))
        .unwrap()
        .gravity;
    assert_eq!(original, after, "existing world's gravity must not change");
}

#[test]
fn default_gravity_propagates_to_new_worlds() {
    // Insert PhysicsSettings2D with a custom gravity BEFORE PhysicsPlugin2D
    // builds; register_settings will see it and skip its own default.
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.world.insert_resource(PhysicsSettings2D {
        gravity: Vector2::new(0.0, -20.0),
        ..Default::default()
    });
    app.add_plugin(PhysicsPlugin2D);
    app.world.register_component::<Transform2D>("Transform2D");
    app.world.register_component::<WorldTransform2D>("WorldTransform2D");

    // World 0 (created at plugin build) should have inherited the custom gravity.
    let g0 = app
        .world
        .resource::<PhysicsWorlds2D>()
        .get(WorldId2D(0))
        .unwrap()
        .gravity;
    assert_eq!(g0, Vector2::new(0.0, -20.0));

    // A lazily-created world should also inherit it via default_gravity.
    let g3 = app
        .world
        .resource_mut::<PhysicsWorlds2D>()
        .get_or_default(WorldId2D(3))
        .gravity;
    assert_eq!(g3, Vector2::new(0.0, -20.0));
}

#[test]
fn body_migrates_between_worlds() {
    let mut app = make_app();
    let e = spawn_dynamic(&mut app, Vector2::ZERO);
    app.update();
    assert!(
        app.world
            .resource::<PhysicsWorlds2D>()
            .get(WorldId2D(0))
            .unwrap()
            .has_body(e)
    );

    // Migrate to world 1.
    app.world.get_component_mut::<Rigidbody2D>(e).unwrap().set_world_id(1);
    app.update();

    let pw = app.world.resource::<PhysicsWorlds2D>();
    assert!(
        !pw.get(WorldId2D(0)).unwrap().has_body(e),
        "body must not remain in the source world after transfer"
    );
    assert!(
        pw.get(WorldId2D(1)).map(|w| w.has_body(e)).unwrap_or(false),
        "body must be present in new world"
    );
}

// -------------------------------------------------------------------
// Extension 3 — Interpolation
// -------------------------------------------------------------------

#[test]
fn interpolation_shadow_present_regardless_of_mode() {
    let mut app = make_app();
    let e = spawn_dynamic(&mut app, Vector2::ZERO);
    app.update();
    assert!(app.world.get_component::<PrevWorldTransform2D>(e).is_some());
}

// Helper resource for `physics_step_does_not_see_in_frame_spawns`. Stores
// the entity reserved by the spawn-once system so the test can inspect it
// across ticks.
#[derive(Default)]
struct SpawnedTestEntity(Option<Entity>);
impl acacia_ecs::Resource for SpawnedTestEntity {}

#[test]
fn physics_step_does_not_see_in_frame_spawns() {
    use acacia_ecs::Commands;
    use acacia_ecs::system::param::ResMut;

    let mut app = make_app();
    app.world.insert_resource(SpawnedTestEntity::default());

    fn spawn_once(mut commands: Commands, mut state: ResMut<SpawnedTestEntity>) {
        if state.0.is_some() {
            return;
        }
        let e = commands.spawn_empty();
        commands.insert(e, Rigidbody2D::default());
        commands.insert(e, circle(0.5));
        commands.insert(e, Transform2D::identity().with_local_position(Vector2::new(0.0, 10.0)));
        commands.insert(
            e,
            acacia_ecs::engine::world_transform_2d(Vector2::new(0.0, 10.0).to_glam(), 0.0, Vector2::ONE.to_glam()),
        );
        state.0 = Some(e);
    }

    app.schedule
        .add_system_to_set(Phase::FixedUpdate, "TestSpawn2D", spawn_once);
    // Both calls required: add_system_to_set populates label_to_idx,
    // configure_set_order is a no-op otherwise.
    app.schedule
        .configure_set_order(Phase::FixedUpdate, "PhysicsWriteback2D", "TestSpawn2D");

    // Tick 1: spawn_once queues the deferred commands AFTER the physics
    // systems have run. After this tick, the entity is alive in ECS but no
    // rapier body has been created yet (sync ran before spawn this frame).
    app.update();
    let e = app
        .world
        .resource::<SpawnedTestEntity>()
        .0
        .expect("spawn_once must have reserved an entity by tick 1");
    let pw = app.world.resource::<PhysicsWorlds2D>();
    assert!(
        !pw.get(WorldId2D(0)).unwrap().has_body(e),
        "physics_step_2d should not see in-frame spawns; rapier body should be absent after tick 1"
    );
    drop(pw);

    // Tick 2: sync runs AFTER tick 1's command flush, sees the entity,
    // creates the rapier body.
    app.update();
    let pw = app.world.resource::<PhysicsWorlds2D>();
    assert!(
        pw.get(WorldId2D(0)).unwrap().has_body(e),
        "rapier body should exist after tick 2 (sync caught up post-flush)"
    );
}

#[test]
fn interpolation_toggle_refreshes_prev() {
    // 30 ticks in None mode (body falls noticeably), then toggle to
    // Interpolate and tick once more. Prev should reflect the global from
    // the previous tick, not the spawn position — writeback
    // unconditionally tracks the previous frame's global so this holds
    // across the mode change.
    let mut app = make_app();
    let e = app.world.spawn();
    app.world
        .insert(e, Rigidbody2D::default().with_interpolation(Interpolation::None));
    app.world.insert(e, circle(0.5));
    app.world.insert(e, local(Vector2::new(0.0, 10.0)));
    app.world.insert(e, global(Vector2::new(0.0, 10.0)));
    for _ in 0..30 {
        app.update();
    }
    let g_after5 = body_pos(&app, e).y;
    assert!(
        g_after5 < 9.5,
        "body should have fallen during warm-up, y was {}",
        g_after5
    );

    // Toggle to Interpolate then tick once.
    app.world
        .get_component_mut::<Rigidbody2D>(e)
        .unwrap()
        .set_interpolation(Interpolation::Interpolate);
    app.update();

    let prev_y = app.world.get_component::<PrevWorldTransform2D>(e).unwrap().position.y;
    assert!(
        (prev_y - g_after5).abs() < 1e-3,
        "prev should hold prior tick's global (={}), not spawn (=10): got {}",
        g_after5,
        prev_y
    );
    assert!(
        (prev_y - 10.0).abs() > 0.1,
        "prev must not be the spawn position: prev_y was {}",
        prev_y
    );
}

#[test]
fn interpolation_shadow_writes_previous_frame_after_each_tick() {
    let mut app = make_app();
    let e = app.world.spawn();
    app.world
        .insert(e, Rigidbody2D::default().with_interpolation(Interpolation::Interpolate));
    app.world.insert(e, circle(0.5));
    app.world.insert(e, local(Vector2::new(0.0, 10.0)));
    app.world.insert(e, global(Vector2::new(0.0, 10.0)));

    app.update();
    let g1 = body_pos(&app, e).y;
    app.update();
    let g2 = body_pos(&app, e).y;
    let p2 = app.world.get_component::<PrevWorldTransform2D>(e).unwrap().position.y;
    assert!(
        (p2 - g1).abs() < 1e-3,
        "prev (after tick 2) should equal global from tick 1: prev={}, g1={}",
        p2,
        g1
    );
    assert!(
        (g2 - p2).abs() > 1e-4,
        "current global should differ from prev: g2={}, p2={}",
        g2,
        p2
    );
}

#[test]
fn game_clock_scale_zero_and_pause_freeze_fixed_step_physics_2d() {
    use acacia_app::{DefaultPlugins, Time};

    let mut app = make_app();
    app.add_plugins(DefaultPlugins);
    let e = spawn_dynamic(&mut app, Vector2::new(0.0, 10.0));

    app.world.resource_mut::<Time>().set_time_scale(0.0).unwrap();
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_seconds_before_schedule(0.1);
    app.update();
    assert!(
        (body_pos(&app, e).y - 10.0).abs() < 1e-6,
        "physics 2d must stay frozen while game clock scale is 0"
    );
    assert!(
        (app.world.resource::<Time>().unscaled_elapsed_time() - 0.1).abs() < 1e-6,
        "real clock must continue advancing while physics is frozen"
    );

    app.world.resource_mut::<Time>().set_time_scale(1.0).unwrap();
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_seconds_before_schedule(0.1);
    app.update();
    let after_move = body_pos(&app, e).y;
    assert!(
        after_move < 10.0,
        "physics 2d must step once game clock scale returns to 1.0, y={after_move}"
    );

    app.world.resource_mut::<Time>().set_paused(true);
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_seconds_before_schedule(0.1);
    app.update();
    assert!(
        (body_pos(&app, e).y - after_move).abs() < 1e-6,
        "physics 2d must freeze while game clock is paused"
    );
}

#[test]
fn teleport_transform_2d_resets_interpolation_and_physics_body() {
    use acacia_ecs::engine::visual_world_transform_2d;
    use acacia_ecs::{Children, Parent};
    use smallvec::SmallVec;

    let mut app = make_app();
    let body = app.world.spawn();
    app.world
        .insert(body, Rigidbody2D::default().with_interpolation(Interpolation::Interpolate));
    app.world.insert(body, circle(0.5));
    app.world.insert(body, local(Vector2::new(0.0, 10.0)));
    app.world.insert(body, global(Vector2::new(0.0, 10.0)));

    let child = app.world.spawn();
    app.world.insert(child, local(Vector2::new(2.0, 0.0)));
    app.world.insert(child, global(Vector2::new(2.0, 10.0)));
    app.world.insert(child, Parent(body));
    app.world.insert(body, Children(SmallVec::from_slice(&[child])));

    // Step several ticks so the body falls and PrevWorldTransform2D diverges from WorldTransform2D.
    for _ in 0..15 {
        app.update();
    }
    let pre_teleport_pos = body_pos(&app, body);
    let pre_teleport_prev = app.world.get_component::<PrevWorldTransform2D>(body).unwrap().position;
    assert!(
        pre_teleport_pos.y < 9.9,
        "body should have fallen before teleport, y={}",
        pre_teleport_pos.y
    );
    assert!((pre_teleport_pos.y - pre_teleport_prev.y).abs() > 1e-4);

    // Teleport far away with a new rotation.
    let dest_pos = Vector2::new(80.0, 40.0);
    let dest_rot = std::f32::consts::FRAC_PI_2;
    let dest = Transform2D::identity()
        .with_local_position(dest_pos)
        .with_local_rotation(dest_rot);
    app.world.teleport_transform_2d(body, dest).unwrap();

    // 1. Interpolation shadow (`PrevWorldTransform2D`) and `visual_world_transform_2d`
    //    reset immediately to the destination at mid-step alpha (no blend back to old pose).
    let prev = *app.world.get_component::<PrevWorldTransform2D>(body).unwrap();
    assert!((prev.position - dest_pos).length() < 1e-4);
    assert!((prev.rotation - dest_rot).abs() < 1e-4);
    let current = *app.world.get_component::<WorldTransform2D>(body).unwrap();
    let visual = visual_world_transform_2d(&app.world, body, &current, 0.5);
    assert!(
        (visual.position() - dest_pos).length() < 1e-4,
        "visual pose at alpha=0.5 must sit at destination, not interpolate from {pre_teleport_prev:?}: got {:?}",
        visual.position()
    );
    assert!((visual.rotation() - dest_rot).abs() < 1e-4);

    // Descendant visual pose also resolves immediately at the teleported destination.
    let child_current = *app.world.get_component::<WorldTransform2D>(child).unwrap();
    let child_visual = visual_world_transform_2d(&app.world, child, &child_current, 0.5);
    assert!(
        (child_visual.position() - Vector2::new(80.0, 42.0)).length() < 1e-4,
        "child visual pose must land on (80, 42), got {:?}",
        child_visual.position()
    );

    // 2. Physics body pose in Rapier resets immediately (before any FixedUpdate tick).
    let (backend_pos, backend_rot) = app
        .world
        .resource::<PhysicsWorlds2D>()
        .get(WorldId2D(0))
        .unwrap()
        .body_pose(body)
        .expect("body must remain in physics world");
    assert!((backend_pos - dest_pos).length() < 1e-4);
    assert!((backend_rot - dest_rot).abs() < 1e-4);

    // 3. The next physics tick steps from the destination, and PrevWorldTransform2D
    //    records the destination rather than the pre-teleport pose.
    app.update();
    let post_tick_pos = body_pos(&app, body);
    let post_tick_prev = app.world.get_component::<PrevWorldTransform2D>(body).unwrap().position;
    assert!((post_tick_prev - dest_pos).length() < 1e-3);
    assert!((post_tick_pos.x - dest_pos.x).abs() < 1e-3);
    assert!(post_tick_pos.y < dest_pos.y && post_tick_pos.y > dest_pos.y - 2.0);
    // Broad-phase queries see the collider at the destination and not at the old pose.
    {
        let worlds = app.world.resource::<PhysicsWorlds2D>();
        let world0 = worlds.get(WorldId2D(0)).unwrap();
        assert!(
            world0
                .raycast(
                pre_teleport_pos - Vector2::UNIT_X * 2.0,
                Vector2::UNIT_X,
                4.0,
                PhysicsQueryFilter2D::default(),
            )
                .is_none(),
            "old position must not hold the teleported body"
        );
        let hit = world0
            .raycast(post_tick_pos - Vector2::UNIT_X * 2.0, Vector2::UNIT_X, 4.0, PhysicsQueryFilter2D::default())
            .expect("destination must hold the teleported body");
        assert_eq!(hit.entity, body);
    }
}

#[test]
fn teleport_transform_2d_resets_kinematic_body_and_descendant_rigidbody() {
    use acacia_ecs::{Children, Parent};
    use smallvec::SmallVec;

    let mut app = make_app();
    let kinematic = app.world.spawn();
    app.world.insert(
        kinematic,
        Rigidbody2D::default()
            .with_body_type(BodyType::Kinematic)
            .with_interpolation(Interpolation::Interpolate),
    );
    app.world.insert(kinematic, circle(0.5));
    app.world.insert(kinematic, local(Vector2::new(1.0, 2.0)));
    app.world.insert(kinematic, global(Vector2::new(1.0, 2.0)));

    let parent = app.world.spawn();
    app.world.insert(parent, local(Vector2::ZERO));
    app.world.insert(parent, global(Vector2::ZERO));
    let child_body = app.world.spawn();
    app.world.insert(
        child_body,
        Rigidbody2D::default()
            .with_body_type(BodyType::Kinematic)
            .with_interpolation(Interpolation::Interpolate),
    );
    app.world.insert(child_body, circle(0.5));
    app.world.insert(child_body, local(Vector2::new(3.0, 0.0)));
    app.world.insert(child_body, global(Vector2::new(3.0, 0.0)));
    app.world.insert(child_body, Parent(parent));
    app.world.insert(parent, Children(SmallVec::from_slice(&[child_body])));

    app.update();

    // Queue a kinematic move, then teleport somewhere else entirely.
    app.world
        .resource_mut::<PhysicsWorlds2D>()
        .get_mut(WorldId2D(0))
        .unwrap()
        .move_position(kinematic, Vector2::new(10.0, 2.0));
    app.world
        .teleport_transform_2d(kinematic, local(Vector2::new(-30.0, 15.0)))
        .unwrap();
    app.world
        .teleport_transform_2d(parent, local(Vector2::new(50.0, -20.0)))
        .unwrap();

    // Both bodies sit at their teleported positions immediately and stay there after stepping.
    {
        let worlds = app.world.resource::<PhysicsWorlds2D>();
        let world0 = worlds.get(WorldId2D(0)).unwrap();
        let (kin_pos, _) = world0.body_pose(kinematic).unwrap();
        assert!((kin_pos - Vector2::new(-30.0, 15.0)).length() < 1e-4);
        let (child_pos, _) = world0.body_pose(child_body).unwrap();
        assert!((child_pos - Vector2::new(53.0, -20.0)).length() < 1e-4);
    }

    app.update();
    assert!((body_pos(&app, kinematic) - Vector2::new(-30.0, 15.0)).length() < 1e-4);
    assert!((body_pos(&app, child_body) - Vector2::new(53.0, -20.0)).length() < 1e-4);
    let child_prev = app.world.get_component::<PrevWorldTransform2D>(child_body).unwrap().position;
    assert!((child_prev - Vector2::new(53.0, -20.0)).length() < 1e-4);
}
