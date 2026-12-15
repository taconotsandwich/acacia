// ---------------------------------------------------------------------
// Slice B1 — Queries
// ---------------------------------------------------------------------

#[test]
fn raycast_hits_closest_collider() {
    let mut app = make_app();
    // Three static boxes along +X at x=1, 3, 5 (half-extent 0.5 so first
    // hit is at x=0.5).
    for x in [1.0_f32, 3.0, 5.0] {
        let e = app.world.spawn();
        app.world.insert(
            e,
            Rigidbody2D {
                body_type: BodyType::Static,
                ..Default::default()
            },
        );
        app.world.insert(e, Collider2D::rect(Vec2::splat(0.5)));
        app.world.insert(e, local(Vec2::new(x, 0.0)));
        app.world.insert(e, global(Vec2::new(x, 0.0)));
    }
    app.update();

    let worlds = app.world.resource::<PhysicsWorlds2D>();
    let hit = worlds
        .get(WorldId2D(0))
        .expect("world 0 should exist")
        .raycast(Vec2::ZERO, Vec2::X, 100.0, PhysicsQueryFilter2D::default())
        .expect("raycast should hit the closest box");
    assert!(
        (hit.distance - 0.5).abs() < 0.05,
        "closest hit at ~0.5, got distance {}",
        hit.distance
    );
}

#[test]
fn raycast_misses_when_no_collider() {
    let mut app = make_app();
    app.update();
    let worlds = app.world.resource::<PhysicsWorlds2D>();
    let hit = worlds.get(WorldId2D(0)).expect("world 0 should exist").raycast(
        Vec2::ZERO,
        Vec2::X,
        100.0,
        PhysicsQueryFilter2D::default(),
    );
    assert!(hit.is_none(), "raycast in empty world should return None");
}

#[test]
fn raycast_respects_max_distance() {
    let mut app = make_app();
    let e = app.world.spawn();
    app.world.insert(
        e,
        Rigidbody2D {
            body_type: BodyType::Static,
            ..Default::default()
        },
    );
    app.world.insert(e, Collider2D::rect(Vec2::splat(0.5)));
    app.world.insert(e, local(Vec2::new(3.0, 0.0)));
    app.world.insert(e, global(Vec2::new(3.0, 0.0)));
    app.update();

    let worlds = app.world.resource::<PhysicsWorlds2D>();
    let hit = worlds.get(WorldId2D(0)).expect("world 0 should exist").raycast(
        Vec2::ZERO,
        Vec2::X,
        0.5,
        PhysicsQueryFilter2D::default(),
    );
    assert!(
        hit.is_none(),
        "raycast with max_distance < target should miss"
    );
}

#[test]
fn raycast_all_returns_multiple_hits_sorted_by_distance() {
    let mut app = make_app();
    for x in [1.0_f32, 3.0, 5.0] {
        let e = app.world.spawn();
        app.world.insert(
            e,
            Rigidbody2D {
                body_type: BodyType::Static,
                ..Default::default()
            },
        );
        app.world.insert(e, Collider2D::rect(Vec2::splat(0.2)));
        app.world.insert(e, local(Vec2::new(x, 0.0)));
        app.world.insert(e, global(Vec2::new(x, 0.0)));
    }
    app.update();
    let worlds = app.world.resource::<PhysicsWorlds2D>();
    let hits = worlds.get(WorldId2D(0)).expect("world 0 should exist").raycast_all(
        Vec2::ZERO,
        Vec2::X,
        100.0,
        PhysicsQueryFilter2D::default(),
    );
    assert_eq!(hits.len(), 3, "should hit all three boxes");
    assert!(hits[0].distance < hits[1].distance);
    assert!(hits[1].distance < hits[2].distance);
}

#[test]
fn raycast_ignore_entity_skips_self() {
    let mut app = make_app();
    let inner = app.world.spawn();
    app.world.insert(
        inner,
        Rigidbody2D {
            body_type: BodyType::Static,
            ..Default::default()
        },
    );
    app.world.insert(inner, Collider2D::rect(Vec2::splat(0.5)));
    app.world.insert(inner, local(Vec2::ZERO));
    app.world.insert(inner, global(Vec2::ZERO));
    let outer = app.world.spawn();
    app.world.insert(
        outer,
        Rigidbody2D {
            body_type: BodyType::Static,
            ..Default::default()
        },
    );
    app.world.insert(outer, Collider2D::rect(Vec2::splat(0.5)));
    app.world.insert(outer, local(Vec2::new(3.0, 0.0)));
    app.world.insert(outer, global(Vec2::new(3.0, 0.0)));
    app.update();

    let worlds = app.world.resource::<PhysicsWorlds2D>();
    let hit = worlds
        .get(WorldId2D(0))
        .expect("world 0 should exist")
        .raycast(
            Vec2::ZERO,
            Vec2::X,
            100.0,
            PhysicsQueryFilter2D {
                ignore: Some(inner),
                ..Default::default()
            },
        )
        .expect("should hit the outer box");
    assert_eq!(hit.entity, outer);
}

#[test]
fn shapecast_circle_finds_first_obstacle() {
    let mut app = make_app();
    let e = app.world.spawn();
    app.world.insert(
        e,
        Rigidbody2D {
            body_type: BodyType::Static,
            ..Default::default()
        },
    );
    app.world.insert(e, Collider2D::rect(Vec2::splat(0.5)));
    app.world.insert(e, local(Vec2::new(3.0, 0.0)));
    app.world.insert(e, global(Vec2::new(3.0, 0.0)));
    app.update();

    let worlds = app.world.resource::<PhysicsWorlds2D>();
    let hit = worlds.get(WorldId2D(0)).expect("world 0 should exist").shape_cast(
        QueryShape2D::Circle { radius: 0.5 },
        Vec2::ZERO,
        0.0,
        Vec2::X,
        100.0,
        PhysicsQueryFilter2D::default(),
    );
    let hit = hit.expect("shapecast should hit");
    assert_eq!(hit.entity, e);
    // Circle of r=0.5 from origin moving +X meets a box at x=3 with half-extent 0.5
    // → first touch at distance ≈ 3 - 0.5 - 0.5 = 2.0
    assert!(
        (hit.distance - 2.0).abs() < 0.1,
        "expected distance ≈ 2.0, got {}",
        hit.distance
    );
}

#[test]
fn overlap_circle_finds_overlapping_bodies() {
    let mut app = make_app();
    // Three static balls near origin.
    let mut entities = Vec::new();
    for offset in [Vec2::ZERO, Vec2::new(0.3, 0.0), Vec2::new(0.0, 0.3)] {
        let e = app.world.spawn();
        app.world.insert(
            e,
            Rigidbody2D {
                body_type: BodyType::Static,
                ..Default::default()
            },
        );
        app.world.insert(e, Collider2D::circle(0.1));
        app.world.insert(e, local(offset));
        app.world.insert(e, global(offset));
        entities.push(e);
    }
    // Place a far-away ball as a non-hit.
    let far = app.world.spawn();
    app.world.insert(
        far,
        Rigidbody2D {
            body_type: BodyType::Static,
            ..Default::default()
        },
    );
    app.world.insert(far, Collider2D::circle(0.1));
    app.world.insert(far, local(Vec2::new(10.0, 0.0)));
    app.world.insert(far, global(Vec2::new(10.0, 0.0)));
    app.update();

    let worlds = app.world.resource::<PhysicsWorlds2D>();
    let hits = worlds
        .get(WorldId2D(0))
        .expect("world 0 should exist")
        .overlap_circle(Vec2::ZERO, 1.0, PhysicsQueryFilter2D::default());
    assert_eq!(
        hits.len(),
        3,
        "should find 3 overlapping bodies within radius 1"
    );
    let entity_ids: std::collections::HashSet<Entity> = hits.iter().map(|h| h.entity).collect();
    for e in &entities {
        assert!(entity_ids.contains(e), "missing entity {:?}", e);
    }
}

#[test]
fn point_inside_returns_only_overlapping_collider() {
    let mut app = make_app();
    let inner = app.world.spawn();
    app.world.insert(
        inner,
        Rigidbody2D {
            body_type: BodyType::Static,
            ..Default::default()
        },
    );
    app.world.insert(inner, Collider2D::circle(1.0));
    app.world.insert(inner, local(Vec2::ZERO));
    app.world.insert(inner, global(Vec2::ZERO));
    let outer = app.world.spawn();
    app.world.insert(
        outer,
        Rigidbody2D {
            body_type: BodyType::Static,
            ..Default::default()
        },
    );
    app.world.insert(outer, Collider2D::circle(1.0));
    app.world.insert(outer, local(Vec2::new(10.0, 0.0)));
    app.world.insert(outer, global(Vec2::new(10.0, 0.0)));
    app.update();

    let worlds = app.world.resource::<PhysicsWorlds2D>();
    let hits = worlds
        .get(WorldId2D(0))
        .expect("world 0 should exist")
        .point_inside(Vec2::new(0.5, 0.5), PhysicsQueryFilter2D::default());
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].entity, inner);
}

#[test]
fn point_inside_excludes_sensors_in_ignore_mode() {
    let mut app = make_app();
    let sensor = app.world.spawn();
    app.world.insert(
        sensor,
        Rigidbody2D {
            body_type: BodyType::Static,
            ..Default::default()
        },
    );
    app.world.insert(sensor, Collider2D::circle(1.0));
    app.world.insert(
        sensor,
        acacia_physics2d::components::ColliderProps2D {
            is_trigger: true,
            ..Default::default()
        },
    );
    app.world.insert(sensor, local(Vec2::ZERO));
    app.world.insert(sensor, global(Vec2::ZERO));
    app.update();

    let worlds = app.world.resource::<PhysicsWorlds2D>();
    let world = worlds.get(WorldId2D(0)).expect("world 0 should exist");
    let hits_ignore = world.point_inside(
        Vec2::ZERO,
        PhysicsQueryFilter2D {
            trigger_mode: acacia_physics2d::queries::QueryTriggerMode2D::Ignore,
            ..Default::default()
        },
    );
    assert!(
        hits_ignore.is_empty(),
        "trigger_mode = Ignore must exclude sensors"
    );

    let hits_collide = world.point_inside(
        Vec2::ZERO,
        PhysicsQueryFilter2D {
            trigger_mode: acacia_physics2d::queries::QueryTriggerMode2D::Collide,
            ..Default::default()
        },
    );
    assert_eq!(
        hits_collide.len(),
        1,
        "trigger_mode = Collide must include sensors"
    );
}

#[test]
fn queries_honors_trigger_mode_only_skipping_solids() {
    let mut app = make_app();

    let solid = app.world.spawn();
    app.world.insert(
        solid,
        Rigidbody2D {
            body_type: BodyType::Static,
            ..Default::default()
        },
    );
    app.world.insert(solid, Collider2D::circle(1.0));
    app.world.insert(solid, local(Vec2::new(3.0, 0.0)));
    app.world.insert(solid, global(Vec2::new(3.0, 0.0)));

    let sensor = app.world.spawn();
    app.world.insert(
        sensor,
        Rigidbody2D {
            body_type: BodyType::Static,
            ..Default::default()
        },
    );
    app.world.insert(sensor, Collider2D::circle(1.0));
    app.world.insert(
        sensor,
        acacia_physics2d::components::ColliderProps2D {
            is_trigger: true,
            ..Default::default()
        },
    );
    app.world.insert(sensor, local(Vec2::new(7.0, 0.0)));
    app.world.insert(sensor, global(Vec2::new(7.0, 0.0)));
    app.update();

    let only_triggers = PhysicsQueryFilter2D {
        trigger_mode: acacia_physics2d::queries::QueryTriggerMode2D::Only,
        ..Default::default()
    };

    let worlds = app.world.resource::<PhysicsWorlds2D>();
    let world = worlds.get(WorldId2D(0)).expect("world 0 should exist");

    let ray_hit = world
        .raycast(Vec2::ZERO, Vec2::X, 20.0, only_triggers)
        .expect("Only mode must skip nearer solid and hit trigger");
    assert_eq!(ray_hit.entity, sensor);

    let all_hits = world.raycast_all(Vec2::ZERO, Vec2::X, 20.0, only_triggers);
    assert_eq!(all_hits.len(), 1);
    assert_eq!(all_hits[0].entity, sensor);

    let shape_hit = world
        .shape_cast(
            QueryShape2D::Circle { radius: 0.25 },
            Vec2::ZERO,
            0.0,
            Vec2::X,
            20.0,
            only_triggers,
        )
        .expect("shapecast in Only mode must hit trigger");
    assert_eq!(shape_hit.entity, sensor);

    let circle_overlaps = world.overlap_circle(Vec2::new(5.0, 0.0), 4.0, only_triggers);
    assert_eq!(circle_overlaps.len(), 1);
    assert_eq!(circle_overlaps[0].entity, sensor);

    let box_overlaps = world.overlap_box(Vec2::new(5.0, 0.0), Vec2::new(4.0, 2.0), 0.0, only_triggers);
    assert_eq!(box_overlaps.len(), 1);
    assert_eq!(box_overlaps[0].entity, sensor);

    let point_solid = world.point_inside(Vec2::new(3.0, 0.0), only_triggers);
    assert!(point_solid.is_empty());

    let point_sensor = world.point_inside(Vec2::new(7.0, 0.0), only_triggers);
    assert_eq!(point_sensor.len(), 1);
    assert_eq!(point_sensor[0].entity, sensor);
}

#[test]
fn physics_world_2d_cast_and_check_query_twins() {
    let mut app = make_app();
    let target = app.world.spawn();
    app.world.insert(
        target,
        Rigidbody2D {
            body_type: BodyType::Static,
            ..Default::default()
        },
    );
    app.world.insert(target, Collider2D::rect(Vec2::new(1.0, 1.0)));
    app.world.insert(target, local(Vec2::new(5.0, 0.0)));
    app.world.insert(target, global(Vec2::new(5.0, 0.0)));
    app.update();

    let worlds = app.world.resource::<PhysicsWorlds2D>();
    let world = worlds.get(WorldId2D(0)).expect("world 0 should exist");
    let filter = PhysicsQueryFilter2D::default();

    let circle_hit = world
        .circle_cast(Vec2::ZERO, 0.5, Vec2::X, 10.0, filter)
        .expect("circle_cast should hit target");
    assert_eq!(circle_hit.entity, target);

    let box_hit = world
        .box_cast(Vec2::ZERO, Vec2::splat(0.5), 0.0, Vec2::X, 10.0, filter)
        .expect("box_cast should hit target");
    assert_eq!(box_hit.entity, target);

    assert!(world.check_circle(Vec2::new(5.0, 0.0), 0.5, filter));
    assert!(!world.check_circle(Vec2::new(20.0, 0.0), 0.5, filter));

    assert!(world.check_box(Vec2::new(5.0, 0.0), Vec2::splat(0.5), 0.0, filter));
    assert!(!world.check_box(Vec2::new(20.0, 0.0), Vec2::splat(0.5), 0.0, filter));

    assert!(world.check_point(Vec2::new(5.0, 0.0), filter));
    assert!(!world.check_point(Vec2::new(20.0, 0.0), filter));
}

// ---------------------------------------------------------------------
// Slice B1 — Layers
// ---------------------------------------------------------------------

#[test]
fn bodies_on_disabled_pair_do_not_collide() {
    let mut app = make_app();

    // Two dynamic balls falling onto floor; layers chosen so they don't
    // collide with each other but BOTH collide with the floor (layer 0).
    let floor = app.world.spawn();
    app.world.insert(
        floor,
        Rigidbody2D {
            body_type: BodyType::Static,
            ..Default::default()
        },
    );
    app.world
        .insert(floor, Collider2D::rect(Vec2::new(10.0, 0.1)));
    set_filter_2d(&mut app, floor, 1 << 0, u32::MAX);
    app.world.insert(floor, local(Vec2::ZERO));
    app.world.insert(floor, global(Vec2::ZERO));

    // Ball A on layer 1, ball B on layer 2, both colliding with layer 0.
    let ball_a = app.world.spawn();
    app.world.insert(ball_a, Rigidbody2D::default());
    app.world.insert(ball_a, Collider2D::circle(0.5));
    set_filter_2d(&mut app, ball_a, 1 << 1, !(1 << 2));
    app.world.insert(ball_a, local(Vec2::new(-0.1, 2.0)));
    app.world.insert(ball_a, global(Vec2::new(-0.1, 2.0)));

    let ball_b = app.world.spawn();
    app.world.insert(ball_b, Rigidbody2D::default());
    app.world.insert(ball_b, Collider2D::circle(0.5));
    set_filter_2d(&mut app, ball_b, 1 << 2, u32::MAX);
    app.world.insert(ball_b, local(Vec2::new(0.1, 2.0)));
    app.world.insert(ball_b, global(Vec2::new(0.1, 2.0)));

    for _ in 0..120 {
        app.update();
    }
    let evs = collision_events(&app);
    // Two balls share x near zero; if layer filtering disabled their pair,
    // there should be NO event where a == ball_a and b == ball_b.
    let a_b_collided = evs.iter().any(|e| {
        (e.entity_a == ball_a && e.entity_b == ball_b)
            || (e.entity_a == ball_b && e.entity_b == ball_a)
    });
    assert!(
        !a_b_collided,
        "balls on disabled layers (1, 2) must not produce a collision event"
    );

    // Both must still have collided with the floor (layer 0 vs 1 and 0 vs 2
    // are still enabled).
    let a_floor = evs.iter().any(|e| {
        (e.entity_a == ball_a || e.entity_b == ball_a)
            && (e.entity_a == floor || e.entity_b == floor)
    });
    let b_floor = evs.iter().any(|e| {
        (e.entity_a == ball_b || e.entity_b == ball_b)
            && (e.entity_a == floor || e.entity_b == floor)
    });
    assert!(a_floor, "ball A must still collide with floor");
    assert!(b_floor, "ball B must still collide with floor");
}

#[test]
fn query_layer_filter_excludes_wrong_layer() {
    let mut app = make_app();
    // Two boxes at x=1 and x=2, on layer 1 and layer 2 respectively.
    let on_one = app.world.spawn();
    app.world.insert(
        on_one,
        Rigidbody2D {
            body_type: BodyType::Static,
            ..Default::default()
        },
    );
    app.world.insert(on_one, Collider2D::rect(Vec2::splat(0.2)));
    set_filter_2d(&mut app, on_one, 1 << 1, u32::MAX);
    app.world.insert(on_one, local(Vec2::new(1.0, 0.0)));
    app.world.insert(on_one, global(Vec2::new(1.0, 0.0)));

    let on_two = app.world.spawn();
    app.world.insert(
        on_two,
        Rigidbody2D {
            body_type: BodyType::Static,
            ..Default::default()
        },
    );
    app.world.insert(on_two, Collider2D::rect(Vec2::splat(0.2)));
    set_filter_2d(&mut app, on_two, 1 << 2, u32::MAX);
    app.world.insert(on_two, local(Vec2::new(2.0, 0.0)));
    app.world.insert(on_two, global(Vec2::new(2.0, 0.0)));
    app.update();

    // Query that only hits layer 2 (mask 0b100).
    let worlds = app.world.resource::<PhysicsWorlds2D>();
    let hit = worlds
        .get(WorldId2D(0))
        .expect("world 0 should exist")
        .raycast(
            Vec2::ZERO,
            Vec2::X,
            100.0,
            PhysicsQueryFilter2D {
                layers: Some(acacia_physics2d::PhysicsLayerMask::new(0b100)),
                ..Default::default()
            },
        )
        .expect("should hit layer-2 box");
    assert_eq!(
        hit.entity, on_two,
        "raycast with layer mask 0b100 must hit only on_two, not on_one"
    );
}
