use acacia_app::{App, DefaultPlugins, Time};
use acacia_core::{BodyType, Entity};
use acacia_ecs::{DEFAULT_FIXED_DELTA_SECS, Transform3D};
use acacia_node::NodePlugin;
use acacia_physics_core::CharacterMotionBuffer3D;
use acacia_physics3d::{CharacterController3D, Collider3D, ColliderShape3D, Rigidbody3D};
use glam::Vec3;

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

fn spawn_placed(app: &mut App, position: Vec3) -> Entity {
    let entity = app.world.spawn();
    let transform = Transform3D::identity().with_local_position(position);
    app.world.insert(entity, transform);
    app.world.insert(entity, transform.to_world());
    entity
}

fn spawn_floor(app: &mut App) -> Entity {
    let floor = spawn_placed(app, Vec3::new(0.0, -0.5, 0.0));
    app.world
        .insert(floor, Rigidbody3D::default().with_body_type(BodyType::Static));
    app.world.insert(floor, box_collider(Vec3::new(20.0, 0.5, 20.0)));
    floor
}

fn capsule_collider() -> Collider3D {
    Collider3D::default().with_shape(ColliderShape3D::Capsule {
        half_height: 0.5,
        radius: 0.3,
    })
}

fn assert_stands_and_walks(with_kinematic_body: bool) {
    let mut app = character_app();
    let floor = spawn_floor(&mut app);

    let controller = CharacterController3D::default();
    let start_y = 0.8 + controller.skin_width;
    let start = Vec3::new(0.0, start_y, 0.0);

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
        assert!(stood_ctrl.is_grounded, "standing character should stay grounded");
        assert_eq!(
            stood_ctrl.ground_entity,
            Some(floor),
            "character grounded on wrong entity while standing"
        );
    }

    let steps = 20;
    let step_x = 0.1;
    for _ in 0..steps {
        app.world
            .resource_mut::<CharacterMotionBuffer3D>()
            .move_by(character, Vec3::new(step_x, 0.0, 0.0));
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
    assert!(walked_ctrl.is_grounded, "walking character should stay grounded");
    assert_eq!(
        walked_ctrl.ground_entity,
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
