use super::*;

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
    drop(joint_comp);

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
        pw.get(WorldId2D(0)).unwrap().joint_count(),
        1,
        "joint should be tracked after sync"
    );
    drop(pw);

    app.world.despawn(b);
    app.update();
    let pw = app.world.resource::<PhysicsWorlds2D>();
    assert_eq!(
        pw.get(WorldId2D(0)).unwrap().joint_count(),
        0,
        "joint must be dropped after one of its bodies is despawned"
    );
}
