use acacia_app::{App, DefaultPlugins, Time};
use acacia_core::{BodyType, Entity, Vector2};
use acacia_ecs::{DEFAULT_FIXED_DELTA_SECS, Transform2D};
use acacia_node::NodePlugin;
use acacia_physics_core::CharacterMotionBuffer2D;
use acacia_physics2d::{CharacterController2D, Collider2D, ColliderShape2D, Rigidbody2D};

use super::PhysicsPlugin2D;

fn character_app() -> App {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_plugin(NodePlugin);
    app.add_plugin(PhysicsPlugin2D);
    app
}

fn step_frame(app: &mut App) {
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
        .advance_seconds_before_schedule(DEFAULT_FIXED_DELTA_SECS);
    app.update();
}

fn spawn_placed(app: &mut App, position: Vector2, rotation: f32) -> Entity {
    let entity = app.world.spawn();
    let transform = Transform2D::identity()
        .with_local_position(position)
        .with_local_rotation(rotation);
    app.world.insert(entity, transform);
    app.world.insert(entity, transform.to_world());
    entity
}

fn spawn_static_box(app: &mut App, position: Vector2, rotation: f32, half_extents: Vector2) -> Entity {
    let entity = spawn_placed(app, position, rotation);
    app.world
        .insert(entity, Rigidbody2D::default().with_body_type(BodyType::Static));
    app.world.insert(
        entity,
        Collider2D::default()
            .with_shape(ColliderShape2D::box_shape(half_extents))
            .unwrap(),
    );
    entity
}

#[test]
fn shallow_floor_penetration_escapes_and_walks_full_distance_2d() {
    let rest_y = 0.8_f32;
    let skin = CharacterController2D::default().skin_width();

    for (floor_center, floor_half) in [
        (Vector2::new(0.0, -0.5), Vector2::new(20.0, 0.5)),
        (Vector2::new(0.0, -1.0), Vector2::new(10.0, 1.0)),
    ] {
        for pen in [0.0001_f32, 0.001, 0.01, skin] {
            let mut app = character_app();
            let floor = spawn_static_box(&mut app, floor_center, 0.0, floor_half);
            let character = spawn_placed(&mut app, Vector2::new(0.0, rest_y - pen), 0.0);
            app.world.insert(character, CharacterController2D::default());

            let steps = 20;
            let step_x = 0.1;
            for _ in 0..steps {
                app.world
                    .resource_mut::<CharacterMotionBuffer2D>()
                    .move_by(character, Vector2::new(step_x, 0.0));
                step_frame(&mut app);
            }

            let pos = app.world.get::<Transform2D>(character).unwrap().local_position();
            let ctrl = app.world.get::<CharacterController2D>(character).unwrap();
            let expected_x = steps as f32 * step_x;
            let expected_y = rest_y + skin;
            assert!(
                (pos.x - expected_x).abs() < 1e-2,
                "2D floor {floor_half:?} pen={pen}: character walked only x={}, expected {expected_x}",
                pos.x
            );
            assert!(
                (pos.y - expected_y).abs() < 1e-3,
                "2D floor {floor_half:?} pen={pen}: character ended at y={}, expected {expected_y}",
                pos.y
            );
            assert!(
                ctrl.is_grounded(),
                "2D floor {floor_half:?} pen={pen}: expected grounded"
            );
            assert_eq!(ctrl.ground_entity(), Some(floor));
        }
    }
}

#[test]
fn shallow_wall_penetration_escapes_and_walks_full_distance_2d() {
    let radius = 0.3_f32;
    let rest_y = 0.8_f32;
    let skin = CharacterController2D::default().skin_width();

    for pen in [0.001_f32, 0.01, skin] {
        let mut app = character_app();
        let _floor = spawn_static_box(&mut app, Vector2::new(0.0, -0.5), 0.0, Vector2::new(20.0, 0.5));
        // Wall right face at x = 0.
        let _wall = spawn_static_box(&mut app, Vector2::new(-1.0, 4.0), 0.0, Vector2::new(1.0, 5.0));

        // Start penetrating wall by `pen`, resting at skin gap on floor, then walk away (+X).
        let start = Vector2::new(radius - pen, rest_y + skin);
        let character = spawn_placed(&mut app, start, 0.0);
        app.world.insert(character, CharacterController2D::default());

        let steps = 20;
        let step_x = 0.1;
        for _ in 0..steps {
            app.world
                .resource_mut::<CharacterMotionBuffer2D>()
                .move_by(character, Vector2::new(step_x, 0.0));
            step_frame(&mut app);
        }

        let pos = app.world.get::<Transform2D>(character).unwrap().local_position();
        let expected_x = radius + skin + steps as f32 * step_x;
        assert!(
            (pos.x - expected_x).abs() < 1e-2,
            "2D wall (+X) pen={pen}: ended at x={}, expected {expected_x}",
            pos.x
        );
        assert!(
            (pos.y - (rest_y + skin)).abs() < 1e-3,
            "2D wall (+X) pen={pen}: drifted in y={}, expected {}",
            pos.y,
            rest_y + skin
        );

        // Also test sliding parallel to the wall (+Y) while penetrating by `pen`.
        let mut wall_app = character_app();
        let _wall = spawn_static_box(&mut wall_app, Vector2::new(-1.0, 4.0), 0.0, Vector2::new(1.0, 10.0));
        let start_y = 1.0_f32;
        let climber = spawn_placed(&mut wall_app, Vector2::new(radius - pen, start_y), 0.0);
        wall_app.world.insert(climber, CharacterController2D::default());

        for _ in 0..steps {
            wall_app
                .world
                .resource_mut::<CharacterMotionBuffer2D>()
                .move_by(climber, Vector2::new(0.0, step_x));
            step_frame(&mut wall_app);
        }

        let pos = wall_app.world.get::<Transform2D>(climber).unwrap().local_position();
        let expected_y = start_y + steps as f32 * step_x;
        assert!(
            (pos.x - (radius + skin)).abs() < 1e-3,
            "2D wall (+Y) pen={pen}: expected skin gap x={}, got {}",
            radius + skin,
            pos.x
        );
        assert!(
            (pos.y - expected_y).abs() < 1e-2,
            "2D wall (+Y) pen={pen}: walked only y={}, expected {expected_y}",
            pos.y
        );
    }
}

#[test]
fn resting_at_skin_gap_two_touching_boxes_and_slope_do_not_jitter_or_climb_2d() {
    let rest_y = 0.8_f32;
    let skin = CharacterController2D::default().skin_width();
    let settle_y = rest_y + skin;

    // 1. Two touching floor boxes meeting seamlessly at x = 0 (top at y = 0).
    let mut seam_app = character_app();
    let _left = spawn_static_box(&mut seam_app, Vector2::new(-5.0, -0.5), 0.0, Vector2::new(5.0, 0.5));
    let _right = spawn_static_box(&mut seam_app, Vector2::new(5.0, -0.5), 0.0, Vector2::new(5.0, 0.5));

    // Character resting directly on the seam at the skin gap.
    let seam_idle = spawn_placed(&mut seam_app, Vector2::new(0.0, settle_y), 0.0);
    seam_app.world.insert(seam_idle, CharacterController2D::default());
    // Character walking smoothly across the seam from x = -1 to x = +1.
    let seam_walker = spawn_placed(&mut seam_app, Vector2::new(-1.0, settle_y), 0.0);
    seam_app.world.insert(seam_walker, CharacterController2D::default());

    let mut min_idle_y = f32::MAX;
    let mut max_idle_y = f32::MIN;
    let mut min_walk_y = f32::MAX;
    let mut max_walk_y = f32::MIN;
    for _ in 0..20 {
        seam_app
            .world
            .resource_mut::<CharacterMotionBuffer2D>()
            .move_by(seam_walker, Vector2::new(0.1, 0.0));
        step_frame(&mut seam_app);

        let idle_pos = seam_app.world.get::<Transform2D>(seam_idle).unwrap().local_position();
        min_idle_y = min_idle_y.min(idle_pos.y);
        max_idle_y = max_idle_y.max(idle_pos.y);
        assert!(
            idle_pos.x.abs() < 1e-4,
            "2D seam idle drifted horizontally: x={}",
            idle_pos.x
        );

        let walk_pos = seam_app.world.get::<Transform2D>(seam_walker).unwrap().local_position();
        min_walk_y = min_walk_y.min(walk_pos.y);
        max_walk_y = max_walk_y.max(walk_pos.y);
    }

    assert!(
        max_idle_y - min_idle_y < 1e-3 && (min_idle_y - settle_y).abs() < 1e-3,
        "2D seam idle jittered or climbed: y range {min_idle_y}..{max_idle_y}"
    );
    let final_walk = seam_app.world.get::<Transform2D>(seam_walker).unwrap().local_position();
    assert!(
        (final_walk.x - 1.0).abs() < 1e-2,
        "2D seam walker did not cross cleanly: x={}",
        final_walk.x
    );
    assert!(
        max_walk_y - min_walk_y < 1e-3 && (final_walk.y - settle_y).abs() < 1e-3,
        "2D seam walker jittered or climbed: y range {min_walk_y}..{max_walk_y}"
    );

    // 2. Resting on a 25-degree slope at the skin gap must not jitter or climb.
    let mut slope_app = character_app();
    let angle = 25.0_f32.to_radians();
    let normal = Vector2::new(-angle.sin(), angle.cos());
    let half_h = 0.5_f32;
    // Place rotated box so its top face passes through the origin with outward normal `normal`.
    let box_center = -normal * half_h;
    let _slope = spawn_static_box(&mut slope_app, box_center, angle, Vector2::new(10.0, half_h));

    // Capsule bottom center is at `pos - (0, 0.5)`; bottom sphere of radius 0.3 rests `skin`
    // off the slope plane through the origin along `normal`:
    // dot(pos - (0, 0.5), normal) = 0.3 + skin  =>  y = 0.5 + (0.3 + skin) / cos(angle).
    let start_y = 0.5 + (0.3 + skin) / angle.cos();
    let slope_char = spawn_placed(&mut slope_app, Vector2::new(0.0, start_y), 0.0);
    slope_app.world.insert(slope_char, CharacterController2D::default());

    // Settle one frame (snap_to_ground adjusts to vertical skin gap), then verify 30 resting frames
    // both with zero motion and with gentle downward gravity.
    step_frame(&mut slope_app);
    let settled = slope_app.world.get::<Transform2D>(slope_char).unwrap().local_position();
    for frame in 0..30 {
        step_frame(&mut slope_app);
        let pos = slope_app.world.get::<Transform2D>(slope_char).unwrap().local_position();
        assert!(
            (pos - settled).length() < 1e-3,
            "2D slope resting character drifted/jittered at frame {frame}: pos={pos:?}, settled={settled:?}"
        );
    }

    // With gentle downward motion on the 25-degree slope (under the 45-degree slope limit),
    // the character slides smoothly down the slope without climbing uphill or bouncing off.
    let mut prev_y = slope_app
        .world
        .get::<Transform2D>(slope_char)
        .unwrap()
        .local_position()
        .y;
    let mut min_clearance = f32::MAX;
    let mut max_clearance = f32::MIN;
    for frame in 0..30 {
        slope_app
            .world
            .resource_mut::<CharacterMotionBuffer2D>()
            .move_by(slope_char, Vector2::new(0.0, -0.02));
        step_frame(&mut slope_app);
        let pos = slope_app.world.get::<Transform2D>(slope_char).unwrap().local_position();
        assert!(
            pos.y <= prev_y + 1e-4,
            "2D slope character climbed uphill under gravity at frame {frame}: y={} > prev_y={prev_y}",
            pos.y
        );
        // Perpendicular clearance of capsule bottom sphere (center at pos - (0, 0.5), radius 0.3)
        // above the slope plane through the origin with outward unit normal `normal`.
        let clearance = (pos - Vector2::new(0.0, 0.5)).dot(normal) - 0.3;
        min_clearance = min_clearance.min(clearance);
        max_clearance = max_clearance.max(clearance);
        prev_y = pos.y;
    }
    assert!(
        min_clearance >= -1e-3 && max_clearance <= skin + 1e-3 && max_clearance - min_clearance < 5e-3,
        "2D slope character jittered off slope under gravity: clearance range {min_clearance}..{max_clearance}"
    );
}
