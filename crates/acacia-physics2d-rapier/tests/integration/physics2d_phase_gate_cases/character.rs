use super::*;

// -------------------------------------------------------------------------
// Stage 8 — CharacterController2D
// -------------------------------------------------------------------------

fn spawn_character(app: &mut App, pos: Vec2) -> Entity {
    let e = app.world.spawn();
    app.world.insert(
        e,
        Rigidbody2D {
            body_type: BodyType2D::Kinematic,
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

#[test]
fn a_disabled_character_controller_2d_reports_no_motion_or_contact() {
    let mut app = new_app();
    let _floor = spawn_static_box(&mut app, Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.1));
    // Start just above the floor so the lateral move is not blocked by the
    // floor's top face; snap_to_ground grounds it.
    let cc = spawn_character(&mut app, Vec2::new(0.0, 0.65));
    app.update();

    queue_motion(&mut app, cc, Vec2::new(0.5, 0.0));
    app.update();
    {
        let controller = app
            .world
            .get_component::<CharacterController2D>(cc)
            .unwrap();
        assert!(controller.is_grounded);
        assert!(controller.velocity.x > 0.4, "{:?}", controller.velocity);
    }

    app.world
        .set_component_enabled::<CharacterController2D>(cc, false);
    app.update();
    let controller = app
        .world
        .get_component::<CharacterController2D>(cc)
        .unwrap();
    assert_eq!(controller.velocity, Vec2::ZERO);
    assert!(!controller.is_grounded);
    assert_eq!(controller.ground_normal, Vec2::ZERO);
    assert_eq!(controller.ground_entity, None);
}
