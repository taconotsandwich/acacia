use acacia_core::engine::EntityBits;

// ---------------------------------------------------------------------
// Slice B1 — Events
// ---------------------------------------------------------------------

/// Drop a dynamic ball onto a static floor and tick enough frames for them
/// to collide. Returns (app, ball, floor).
fn make_ball_on_floor(initial_y: f32) -> (App, Entity, Entity) {
    let mut app = make_app();
    let floor = app.world.spawn();
    app.world
        .insert(floor, Rigidbody2D::default().with_body_type(BodyType::Static));
    app.world.insert(floor, rect(Vector2::new(10.0, 0.1)));
    app.world.insert(floor, local(Vector2::ZERO));
    app.world.insert(floor, global(Vector2::ZERO));

    let ball = app.world.spawn();
    app.world.insert(ball, Rigidbody2D::default());
    app.world.insert(ball, circle(0.5));
    app.world.insert(ball, local(Vector2::new(0.0, initial_y)));
    app.world.insert(ball, global(Vector2::new(0.0, initial_y)));
    (app, ball, floor)
}

fn collision_events(app: &App) -> Vec<CollisionEvent2D> {
    app.world
        .read_events::<CollisionEvent2D>()
        .map(|s| s.to_vec())
        .unwrap_or_default()
}

fn trigger_events(app: &App) -> Vec<TriggerEvent2D> {
    app.world
        .read_events::<TriggerEvent2D>()
        .map(|s| s.to_vec())
        .unwrap_or_default()
}

#[test]
fn plugin_registers_new_resources_and_events() {
    let app = make_app();
    // EventReader-backed read_events returns Some([]) when the event type
    // is registered but no events have been sent.
    assert!(app.world.read_events::<CollisionEvent2D>().is_some());
    assert!(app.world.read_events::<TriggerEvent2D>().is_some());
}

#[test]
fn collision_enter_event_fires_on_first_contact() {
    let (mut app, ball, floor) = make_ball_on_floor(1.5);
    // Tick until contact happens. Default gravity, ~60 frames should be
    // plenty for a ball at y=1.5 with radius 0.5 to hit a floor of
    // half-height 0.1 at y=0.
    let mut seen_enter = false;
    for _ in 0..120 {
        app.update();
        for ev in collision_events(&app) {
            if matches!(ev.phase, PhysicsEventPhase::Enter)
                && (ev.entity_a == ball || ev.entity_b == ball)
                && (ev.entity_a == floor || ev.entity_b == floor)
            {
                assert!(
                    !ev.contacts().is_empty(),
                    "Enter event must carry at least one contact point"
                );
                seen_enter = true;
                break;
            }
        }
        if seen_enter {
            break;
        }
    }
    assert!(seen_enter, "ball must Enter contact with floor");
}

#[test]
fn collision_enter_reports_how_fast_the_bodies_met() {
    let (mut app, ball, floor) = make_ball_on_floor(1.5);
    app.add_resource(FixedTimestep {
        fixed_delta_secs: DEFAULT_FIXED_DELTA_SECS,
        delta_secs: DEFAULT_FIXED_DELTA_SECS,
        max_iterations: 1,
        ..FixedTimestep::new()
    });

    let mut velocities = Vec::new();
    let mut enter = None;
    for _ in 0..120 {
        velocities.push({
            let worlds = app
                .world
                .get_resource::<PhysicsWorlds2D>()
                .expect("the plugin adds the physics worlds");
            worlds
                .get(WorldId2D(0))
                .and_then(|physics| physics.linear_velocity(ball))
                .unwrap_or(Vector2::ZERO)
        });
        app.update();
        enter = collision_events(&app).into_iter().find(|ev| {
            matches!(ev.phase, PhysicsEventPhase::Enter)
                && [ev.entity_a, ev.entity_b].contains(&ball)
                && [ev.entity_a, ev.entity_b].contains(&floor)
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
fn collision_stay_event_fires_each_tick_while_in_contact() {
    let (mut app, _ball, _floor) = make_ball_on_floor(1.5);
    for _ in 0..120 {
        app.update();
        if collision_events(&app)
            .iter()
            .any(|e| matches!(e.phase, PhysicsEventPhase::Enter))
        {
            break;
        }
    }
    // Now the ball should be in contact; the next few ticks should produce
    // Stay events.
    let mut stay_count = 0;
    for _ in 0..5 {
        app.update();
        stay_count += collision_events(&app)
            .iter()
            .filter(|e| matches!(e.phase, PhysicsEventPhase::Stay))
            .count();
    }
    assert!(
        stay_count >= 3,
        "Stay events should fire each tick while in contact; got {}",
        stay_count
    );
}

#[test]
fn collision_exit_event_fires_when_bodies_separate() {
    let (mut app, ball, _floor) = make_ball_on_floor(1.5);
    for _ in 0..120 {
        app.update();
        if collision_events(&app)
            .iter()
            .any(|e| matches!(e.phase, PhysicsEventPhase::Enter))
        {
            break;
        }
    }
    // Yeet the ball straight up.
    app.world
        .resource_mut::<ForceBuffer2D>()
        .add_impulse(ball, Vector2::new(0.0, 50.0));
    let mut seen_exit = false;
    for _ in 0..60 {
        app.update();
        if collision_events(&app)
            .iter()
            .any(|e| matches!(e.phase, PhysicsEventPhase::Exit))
        {
            seen_exit = true;
            break;
        }
    }
    assert!(seen_exit, "ball must Exit contact after impulse");
}

#[test]
fn trigger_enter_event_fires_when_overlap_starts() {
    let mut app = make_app();
    // Static sensor at origin.
    let sensor = app.world.spawn();
    app.world
        .insert(sensor, Rigidbody2D::default().with_body_type(BodyType::Static));
    app.world.insert(sensor, circle(1.0).with_is_trigger(true));
    app.world.insert(sensor, local(Vector2::ZERO));
    app.world.insert(sensor, global(Vector2::ZERO));

    // Dynamic ball above, falling into the sensor.
    let ball = app.world.spawn();
    app.world.insert(ball, Rigidbody2D::default());
    app.world.insert(ball, circle(0.2));
    app.world.insert(ball, local(Vector2::new(0.0, 1.5)));
    app.world.insert(ball, global(Vector2::new(0.0, 1.5)));

    let mut seen = false;
    for _ in 0..120 {
        app.update();
        if trigger_events(&app)
            .iter()
            .any(|e| matches!(e.phase, PhysicsEventPhase::Enter) && (e.entity_a == ball || e.entity_b == ball))
        {
            seen = true;
            break;
        }
    }
    assert!(seen, "trigger Enter must fire when ball enters sensor");
}

#[test]
fn despawn_emits_exit_event_for_active_pair() {
    let (mut app, ball, _floor) = make_ball_on_floor(1.5);
    for _ in 0..120 {
        app.update();
        if collision_events(&app)
            .iter()
            .any(|e| matches!(e.phase, PhysicsEventPhase::Enter))
        {
            break;
        }
    }
    // Despawn the ball mid-contact.
    app.world.despawn(ball);
    let mut seen_exit = false;
    for _ in 0..3 {
        app.update();
        if collision_events(&app)
            .iter()
            .any(|e| matches!(e.phase, PhysicsEventPhase::Exit))
        {
            seen_exit = true;
            break;
        }
    }
    assert!(seen_exit, "despawn must trigger synthetic Exit event");
}

#[test]
fn drain_collision_events_returns_pending_then_empties() {
    let (mut app, _ball, _floor) = make_ball_on_floor(1.5);
    for _ in 0..120 {
        app.update();
        // Just need to make sure SOMETHING happens.
    }
    // After app.update() runs publish_2d, the world's pending buffers are
    // already drained. Confirm:
    let drained = {
        let mut worlds = app.world.resource_mut::<PhysicsWorlds2D>();
        worlds.get_mut(WorldId2D(0)).unwrap().drain_collision_events()
    };
    assert!(
        drained.is_empty(),
        "drain after publish should be empty (events flowed to EventWriter)"
    );
}

#[test]
fn events_isolated_per_world() {
    let mut app = make_app();
    app.world.resource_mut::<PhysicsWorlds2D>().get_or_default(WorldId2D(1));

    fn spawn_pair(app: &mut App, world: WorldId2D) -> (Entity, Entity) {
        let floor = app.world.spawn();
        app.world.insert(
            floor,
            Rigidbody2D::default()
                .with_body_type(BodyType::Static)
                .with_world_id((world).0),
        );
        app.world.insert(floor, rect(Vector2::new(10.0, 0.1)));
        app.world.insert(floor, local(Vector2::ZERO));
        app.world.insert(floor, global(Vector2::ZERO));
        let ball = app.world.spawn();
        app.world.insert(ball, Rigidbody2D::default().with_world_id((world).0));
        app.world.insert(ball, circle(0.5));
        app.world.insert(ball, local(Vector2::new(0.0, 1.5)));
        app.world.insert(ball, global(Vector2::new(0.0, 1.5)));
        (ball, floor)
    }
    let (ball0, _floor0) = spawn_pair(&mut app, WorldId2D(0));
    let (ball1, _floor1) = spawn_pair(&mut app, WorldId2D(1));

    // Accumulate Enter events across ticks — the EventReader queue swaps
    // every frame, so a one-shot read at the end would miss earlier Enters.
    let mut world0_enters = 0;
    let mut world1_enters = 0;
    for _ in 0..120 {
        app.update();
        for ev in collision_events(&app) {
            if !matches!(ev.phase, PhysicsEventPhase::Enter) {
                continue;
            }
            if ev.entity_a == ball0 || ev.entity_b == ball0 {
                world0_enters += 1;
            }
            if ev.entity_a == ball1 || ev.entity_b == ball1 {
                world1_enters += 1;
            }
        }
    }
    assert!(world0_enters > 0, "world 0 should produce an Enter for its ball");
    assert!(world1_enters > 0, "world 1 should produce an Enter for its ball");
}

#[test]
fn trigger_on_disabled_pair_does_not_fire() {
    let mut app = make_app();
    // Disable collision between layer 1 and layer 2.

    // Sensor on layer 1.
    let sensor = app.world.spawn();
    app.world
        .insert(sensor, Rigidbody2D::default().with_body_type(BodyType::Static));
    app.world.insert(sensor, circle(1.0).with_is_trigger(true));
    set_filter_2d(&mut app, sensor, 1 << 1, !(1 << 2));
    app.world.insert(sensor, local(Vector2::ZERO));
    app.world.insert(sensor, global(Vector2::ZERO));

    // Ball on layer 2 — should NOT trigger.
    let ball = app.world.spawn();
    app.world.insert(ball, Rigidbody2D::default());
    app.world.insert(ball, circle(0.2));
    set_filter_2d(&mut app, ball, 1 << 2, u32::MAX);
    app.world.insert(ball, local(Vector2::new(0.0, 1.5)));
    app.world.insert(ball, global(Vector2::new(0.0, 1.5)));

    for _ in 0..120 {
        app.update();
    }
    let evs = trigger_events(&app);
    let crossed = evs
        .iter()
        .any(|e| (e.entity_a == ball || e.entity_b == ball) && (e.entity_a == sensor || e.entity_b == sensor));
    assert!(
        !crossed,
        "trigger between layers 1 and 2 (matrix disabled) must NOT fire"
    );
}

#[test]
fn event_pair_ordering_is_deterministic() {
    let (mut app, ball, floor) = make_ball_on_floor(1.5);
    let mut found = None;
    for _ in 0..120 {
        app.update();
        for ev in collision_events(&app) {
            if matches!(ev.phase, PhysicsEventPhase::Enter)
                && (ev.entity_a == ball || ev.entity_b == ball)
                && (ev.entity_a == floor || ev.entity_b == floor)
            {
                found = Some(ev);
                break;
            }
        }
        if found.is_some() {
            break;
        }
    }
    let ev = found.expect("must see Enter event");
    // Canonical: smaller entity index first.
    assert!(
        ev.entity_a.index() <= ev.entity_b.index()
            || (ev.entity_a.index() == ev.entity_b.index() && ev.entity_a.generation() <= ev.entity_b.generation()),
        "entity_a should be the canonical-smaller entity; got a={:?}, b={:?}",
        ev.entity_a,
        ev.entity_b
    );
}

#[test]
fn contact_normals_point_from_the_first_entity_to_the_second() {
    let (mut app, ball, _) = make_ball_on_floor(1.5);
    let mut seen = 0;
    for _ in 0..120 {
        app.update();
        for event in collision_events(&app) {
            let up = if event.entity_b == ball { 1.0 } else { -1.0 };
            for contact in event.contacts() {
                assert!(contact.normal.y * up > 0.9, "{event:?}");
                seen += 1;
            }
        }
    }
    assert!(seen > 0, "the ball must touch the floor");
}
