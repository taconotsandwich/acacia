use super::*;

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
        Collider2D::edge(vec![Vec2::new(-5.0, 0.0), Vec2::new(5.0, 0.0)]),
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
//     headed for a thin kinematic wall at x=1.0. Rapier sweeps every fast
//     body against fixed colliders on its own, so a static wall stops both;
//     ccd_enabled adds the sweep against bodies that are not fixed. Without
//     it, the body integrates ≈3.33 units in one tick at dt=1/60 and tunnels
//     straight through the kinematic wall. With it, rapier's shape-cast sweep
//     prevents the overshoot and the body lands on the near side (or stopped
//     on contact).
// -------------------------------------------------------------------------

#[test]
fn ccd_prevents_tunneling_through_thin_kinematic_collider() {
    fn run_scenario(ccd_enabled: bool, wall_type: BodyType2D) -> (f32, bool) {
        let mut app = new_app();

        // Thin wall: rect of half-extents (0.05, 1.0) centered at x = 1.0.
        // Total wall thickness = 0.1 along X.
        let wall_x: f32 = 1.0;
        let wall_half_x: f32 = 0.05;
        let wall = app.world.spawn();
        app.world.insert(
            wall,
            Rigidbody2D {
                body_type: wall_type,
                ..Rigidbody2D::default()
            },
        );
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
            .get_mut(WorldId2D(0))
            .expect("default world 0 exists")
            .set_linear_velocity(ball, Vec2::new(200.0, 0.0));
        app.update();

        let pos_x = app.world.get::<GlobalTransform2D>(ball).unwrap().position.x;
        let collided = collision_events_for_pair(&app, ball, wall)
            .iter()
            .any(|(_, _, k)| *k == "Enter");
        (pos_x, collided)
    }

    let (pos_no_ccd, _) = run_scenario(false, BodyType2D::Kinematic);
    let (pos_with_ccd, ccd_collided) = run_scenario(true, BodyType2D::Kinematic);
    let (pos_static_wall, _) = run_scenario(false, BodyType2D::Static);

    let wall_far_side = 1.0 + 0.05; // wall_x + wall_half_x

    // A fixed wall stops a fast body whether or not it asks for CCD.
    assert!(
        pos_static_wall < wall_far_side,
        "a static wall must stop a fast body without CCD (expected x < {}, got x = {})",
        wall_far_side,
        pos_static_wall
    );

    // Without CCD: a single 1/60 s integration step with v = 200 moves the
    // body ~3.33 units, so it ends up past the kinematic wall's far side.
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
    let w = pw.get(WorldId2D(0)).unwrap();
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
        .get_or_default(WorldId2D(0))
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
        let w = pw.get(WorldId2D(0)).unwrap();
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
        .get_mut(WorldId2D(0))
        .unwrap()
        .set_angular_velocity(parent, omega);

    // dt = 1/60, so 60 ticks ≈ 1 s of simulated time.
    for _ in 0..60 {
        app.update();
    }

    let pw = app.world.resource::<PhysicsWorlds2D>();
    let w = pw.get(WorldId2D(0)).unwrap();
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
