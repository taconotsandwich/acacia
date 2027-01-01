use acacia_app::{App, DefaultPlugins, Time};
use acacia_core::{BodyType, Entity, Quaternion, Vector3};
use acacia_ecs::{DEFAULT_FIXED_DELTA_SECS, Transform3D};
use acacia_node::NodePlugin;
use acacia_physics_core::CharacterMotionBuffer3D;
use acacia_physics3d::{CharacterController3D, Collider3D, ColliderShape3D, Rigidbody3D};

use super::{PhysicsPlugin3D, box_collider};

fn character_app() -> App {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_plugin(NodePlugin);
    app.add_plugin(PhysicsPlugin3D);
    app
}

fn step_frame(app: &mut App) {
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
        .advance_seconds_before_schedule(DEFAULT_FIXED_DELTA_SECS);
    app.update();
}

fn spawn_placed(app: &mut App, position: Vector3) -> Entity {
    let entity = app.world.spawn();
    let transform = Transform3D::identity().with_local_position(position);
    app.world.insert(entity, transform);
    app.world.insert(entity, transform.to_world());
    entity
}

fn spawn_floor(app: &mut App) -> Entity {
    let floor = spawn_placed(app, Vector3::new(0.0, -0.5, 0.0));
    app.world
        .insert(floor, Rigidbody3D::default().with_body_type(BodyType::Static));
    app.world.insert(floor, box_collider(Vector3::new(20.0, 0.5, 20.0)));
    floor
}

fn capsule_collider() -> Collider3D {
    Collider3D::default()
        .with_shape(ColliderShape3D::capsule(0.5, 0.3))
        .unwrap()
}

fn assert_stands_and_walks(with_kinematic_body: bool) {
    let mut app = character_app();
    let floor = spawn_floor(&mut app);

    let controller = CharacterController3D::default();
    let start_y = 0.8 + controller.skin_width();
    let start = Vector3::new(0.0, start_y, 0.0);

    let character = spawn_placed(&mut app, start);
    app.world.insert(character, controller);
    app.world.insert(character, capsule_collider());
    if with_kinematic_body {
        app.world
            .insert(character, Rigidbody3D::default().with_body_type(BodyType::Kinematic));
    }

    for _ in 0..5 {
        step_frame(&mut app);
    }

    {
        let stood_pos = app.world.get::<Transform3D>(character).unwrap().local_position();
        let stood_ctrl = app.world.get::<CharacterController3D>(character).unwrap();
        assert!(
            (stood_pos - start).length() < 1e-3,
            "character with own collider drifted while standing still: pos={stood_pos:?}, expected={start:?}"
        );
        assert!(stood_ctrl.is_grounded(), "standing character should stay grounded");
        assert_eq!(
            stood_ctrl.ground_entity(),
            Some(floor),
            "character grounded on wrong entity while standing"
        );
    }

    let steps = 20;
    let step_x = 0.1;
    for _ in 0..steps {
        app.world
            .resource_mut::<CharacterMotionBuffer3D>()
            .move_by(character, Vector3::new(step_x, 0.0, 0.0));
        step_frame(&mut app);
    }

    let walked_pos = app.world.get::<Transform3D>(character).unwrap().local_position();
    let walked_ctrl = app.world.get::<CharacterController3D>(character).unwrap();
    let expected_x = steps as f32 * step_x;
    assert!(
        (walked_pos.x - expected_x).abs() < 1e-2,
        "character with own collider did not walk full distance: x={}, expected={expected_x}",
        walked_pos.x
    );
    assert!(
        (walked_pos.y - start_y).abs() < 1e-2,
        "character drifted vertically while walking: y={}, expected={start_y}",
        walked_pos.y
    );
    assert!(
        walked_pos.z.abs() < 1e-3,
        "character drifted laterally while walking: z={}",
        walked_pos.z
    );
    assert!(walked_ctrl.is_grounded(), "walking character should stay grounded");
    assert_eq!(
        walked_ctrl.ground_entity(),
        Some(floor),
        "character grounded on wrong entity while walking"
    );
}

#[test]
fn character_with_own_bare_collider_stands_and_walks_on_floor() {
    assert_stands_and_walks(false);
}

#[test]
fn character_with_kinematic_body_and_collider_stands_and_walks_on_floor() {
    assert_stands_and_walks(true);
}

fn spawn_static_box_3d(app: &mut App, position: Vector3, rotation: Quaternion, half_extents: Vector3) -> Entity {
    let entity = app.world.spawn();
    let transform = Transform3D::identity()
        .with_local_position(position)
        .with_local_rotation(rotation);
    app.world.insert(entity, transform);
    app.world.insert(entity, transform.to_world());
    app.world
        .insert(entity, Rigidbody3D::default().with_body_type(BodyType::Static));
    app.world.insert(entity, box_collider(half_extents));
    entity
}

#[test]
fn shallow_floor_penetration_escapes_and_walks_full_distance_3d() {
    let rest_y = 0.8_f32;
    let skin = CharacterController3D::default().skin_width();

    for pen in [0.0001_f32, 0.001, 0.01, skin] {
        let mut app = character_app();
        let floor = spawn_floor(&mut app);
        let character = spawn_placed(&mut app, Vector3::new(0.0, rest_y - pen, 0.0));
        app.world.insert(character, CharacterController3D::default());

        let steps = 20;
        let step_x = 0.1;
        for _ in 0..steps {
            app.world
                .resource_mut::<CharacterMotionBuffer3D>()
                .move_by(character, Vector3::new(step_x, 0.0, 0.0));
            step_frame(&mut app);
        }

        let pos = app.world.get::<Transform3D>(character).unwrap().local_position();
        let ctrl = app.world.get::<CharacterController3D>(character).unwrap();
        let expected_x = steps as f32 * step_x;
        let expected_y = rest_y + skin;
        assert!(
            (pos.x - expected_x).abs() < 1e-2,
            "3D floor pen={pen}: character walked only x={}, expected {expected_x}",
            pos.x
        );
        assert!(
            (pos.y - expected_y).abs() < 1e-3,
            "3D floor pen={pen}: character ended at y={}, expected {expected_y}",
            pos.y
        );
        assert!(ctrl.is_grounded(), "3D floor pen={pen}: expected grounded");
        assert_eq!(ctrl.ground_entity(), Some(floor));
    }
}

#[test]
fn shallow_wall_penetration_escapes_and_walks_full_distance_3d() {
    let radius = 0.3_f32;
    let rest_y = 0.8_f32;
    let skin = CharacterController3D::default().skin_width();

    for pen in [0.0001_f32, 0.001, 0.01, skin] {
        let mut app = character_app();
        let floor = spawn_floor(&mut app);
        // Wall +X face at x = 0.
        let _wall = spawn_static_box_3d(
            &mut app,
            Vector3::new(-1.0, 4.0, 0.0),
            Quaternion::IDENTITY,
            Vector3::new(1.0, 5.0, 20.0),
        );

        let character = spawn_placed(&mut app, Vector3::new(radius - pen, rest_y + skin, 0.0));
        app.world.insert(character, CharacterController3D::default());

        // Walk parallel to the wall along +Z.
        let steps = 20;
        let step_z = 0.1;
        for _ in 0..steps {
            app.world
                .resource_mut::<CharacterMotionBuffer3D>()
                .move_by(character, Vector3::new(0.0, 0.0, step_z));
            step_frame(&mut app);
        }

        let pos = app.world.get::<Transform3D>(character).unwrap().local_position();
        let ctrl = app.world.get::<CharacterController3D>(character).unwrap();
        let expected_z = steps as f32 * step_z;
        assert!(
            (pos.x - (radius + skin)).abs() < 1e-3,
            "3D wall (+Z) pen={pen}: expected skin gap x={}, got {}",
            radius + skin,
            pos.x
        );
        assert!(
            (pos.z - expected_z).abs() < 1e-2,
            "3D wall (+Z) pen={pen}: walked only z={}, expected {expected_z}",
            pos.z
        );
        assert!(
            (pos.y - (rest_y + skin)).abs() < 1e-3,
            "3D wall (+Z) pen={pen}: drifted in y={}, expected {}",
            pos.y,
            rest_y + skin
        );
        assert!(ctrl.is_grounded());
        assert_eq!(ctrl.ground_entity(), Some(floor));
    }
}

#[test]
fn resting_at_skin_gap_two_touching_boxes_and_slope_do_not_jitter_or_climb_3d() {
    let rest_y = 0.8_f32;
    let skin = CharacterController3D::default().skin_width();
    let settle_y = rest_y + skin;

    // 1. Two touching floor boxes meeting seamlessly at x = 0 (top at y = 0).
    let mut seam_app = character_app();
    let _left = spawn_static_box_3d(
        &mut seam_app,
        Vector3::new(-5.0, -0.5, 0.0),
        Quaternion::IDENTITY,
        Vector3::new(5.0, 0.5, 10.0),
    );
    let _right = spawn_static_box_3d(
        &mut seam_app,
        Vector3::new(5.0, -0.5, 0.0),
        Quaternion::IDENTITY,
        Vector3::new(5.0, 0.5, 10.0),
    );

    let seam_idle = spawn_placed(&mut seam_app, Vector3::new(0.0, settle_y, 0.0));
    seam_app.world.insert(seam_idle, CharacterController3D::default());
    let seam_walker = spawn_placed(&mut seam_app, Vector3::new(-1.0, settle_y, 0.0));
    seam_app.world.insert(seam_walker, CharacterController3D::default());

    let mut min_idle_y = f32::MAX;
    let mut max_idle_y = f32::MIN;
    let mut min_walk_y = f32::MAX;
    let mut max_walk_y = f32::MIN;
    for _ in 0..20 {
        seam_app
            .world
            .resource_mut::<CharacterMotionBuffer3D>()
            .move_by(seam_walker, Vector3::new(0.1, 0.0, 0.0));
        step_frame(&mut seam_app);

        let idle_pos = seam_app.world.get::<Transform3D>(seam_idle).unwrap().local_position();
        min_idle_y = min_idle_y.min(idle_pos.y);
        max_idle_y = max_idle_y.max(idle_pos.y);
        assert!(
            idle_pos.x.abs() < 1e-4 && idle_pos.z.abs() < 1e-4,
            "3D seam idle drifted horizontally: pos={idle_pos:?}"
        );

        let walk_pos = seam_app.world.get::<Transform3D>(seam_walker).unwrap().local_position();
        min_walk_y = min_walk_y.min(walk_pos.y);
        max_walk_y = max_walk_y.max(walk_pos.y);
    }

    assert!(
        max_idle_y - min_idle_y < 1e-3 && (min_idle_y - settle_y).abs() < 1e-3,
        "3D seam idle jittered or climbed: y range {min_idle_y}..{max_idle_y}"
    );
    let final_walk = seam_app.world.get::<Transform3D>(seam_walker).unwrap().local_position();
    assert!(
        (final_walk.x - 1.0).abs() < 1e-2,
        "3D seam walker did not cross cleanly: x={}",
        final_walk.x
    );
    assert!(
        max_walk_y - min_walk_y < 1e-3 && (final_walk.y - settle_y).abs() < 1e-3,
        "3D seam walker jittered or climbed: y range {min_walk_y}..{max_walk_y}"
    );

    // 2. Resting on a 25-degree slope at the skin gap must not jitter or climb.
    let mut slope_app = character_app();
    let angle = 25.0_f32.to_radians();
    let normal = Vector3::new(-angle.sin(), angle.cos(), 0.0);
    let half_h = 0.5_f32;
    let box_center = -normal * half_h;
    let _slope = spawn_static_box_3d(
        &mut slope_app,
        box_center,
        Quaternion::create_from_axis_angle(Vector3::UNIT_Z, angle),
        Vector3::new(10.0, half_h, 10.0),
    );

    let start_y = 0.5 + (0.3 + skin) / angle.cos();
    let slope_char = spawn_placed(&mut slope_app, Vector3::new(0.0, start_y, 0.0));
    slope_app.world.insert(slope_char, CharacterController3D::default());

    step_frame(&mut slope_app);
    let settled = slope_app.world.get::<Transform3D>(slope_char).unwrap().local_position();
    for frame in 0..30 {
        step_frame(&mut slope_app);
        let pos = slope_app.world.get::<Transform3D>(slope_char).unwrap().local_position();
        assert!(
            (pos - settled).length() < 1e-3,
            "3D slope resting character drifted/jittered at frame {frame}: pos={pos:?}, settled={settled:?}"
        );
    }

    // With gentle downward motion on the 25-degree slope (under the 45-degree slope limit),
    // the character slides smoothly down the slope without climbing uphill or bouncing off.
    let mut prev_y = slope_app
        .world
        .get::<Transform3D>(slope_char)
        .unwrap()
        .local_position()
        .y;
    let mut min_clearance = f32::MAX;
    let mut max_clearance = f32::MIN;
    for frame in 0..30 {
        slope_app
            .world
            .resource_mut::<CharacterMotionBuffer3D>()
            .move_by(slope_char, Vector3::new(0.0, -0.02, 0.0));
        step_frame(&mut slope_app);
        let pos = slope_app.world.get::<Transform3D>(slope_char).unwrap().local_position();
        assert!(
            pos.y <= prev_y + 1e-4,
            "3D slope character climbed uphill under gravity at frame {frame}: y={} > prev_y={prev_y}",
            pos.y
        );
        let clearance = (pos - Vector3::new(0.0, 0.5, 0.0)).dot(normal) - 0.3;
        min_clearance = min_clearance.min(clearance);
        max_clearance = max_clearance.max(clearance);
        prev_y = pos.y;
    }
    assert!(
        min_clearance >= -1e-3 && max_clearance <= skin + 1e-3 && max_clearance - min_clearance < 5e-3,
        "3D slope character jittered off slope under gravity: clearance range {min_clearance}..{max_clearance}"
    );
}
