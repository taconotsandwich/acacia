use acacia_core::Entity;
use acacia_physics3d::{Joint3D, JointType3D};

use super::*;

/// An app that runs one fixed tick per update.
fn ticking_app() -> App {
    let mut app = make_app();
    app.add_resource(FixedTimestep {
        fixed_delta_secs: DEFAULT_FIXED_DELTA_SECS,
        delta_secs: DEFAULT_FIXED_DELTA_SECS,
        max_iterations: 1,
        ..FixedTimestep::new()
    });
    app
}

fn spawn_body(app: &mut App, position: Vec3) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        Rigidbody3D {
            gravity_scale: 0.0,
            ..Rigidbody3D::default()
        },
    );
    app.world.add_component(entity, Collider3D::sphere(0.5));
    app.world.add_component(entity, make_transform(position));
    app.world
        .add_component(entity, make_global_transform(position));
    entity
}

fn has_body(app: &App, entity: Entity) -> bool {
    app.world.resource::<PhysicsWorld3D>().has_body(entity)
}

fn has_collider(app: &App, entity: Entity) -> bool {
    app.world.resource::<PhysicsWorld3D>().has_collider(entity)
}

fn has_joint(app: &App, entity: Entity) -> bool {
    app.world.resource::<PhysicsWorld3D>().has_joint(entity)
}

#[test]
fn a_disabled_collider_leaves_the_simulation_and_returns_on_enable() {
    let mut app = ticking_app();
    let entity = spawn_body(&mut app, Vec3::ZERO);
    app.update();
    assert!(has_collider(&app, entity));

    app.world.set_component_enabled::<Collider3D>(entity, false);
    app.update();
    assert!(!has_collider(&app, entity));
    assert!(has_body(&app, entity), "the body keeps simulating");

    app.world.set_component_enabled::<Collider3D>(entity, true);
    app.update();
    assert!(has_collider(&app, entity));
}

#[test]
fn a_disabled_child_collider_leaves_the_simulation() {
    let mut app = ticking_app();
    let body = spawn_body(&mut app, Vec3::ZERO);
    let child = app.world.spawn();
    app.world.add_component(child, Collider3D::sphere(0.25));
    app.world.add_component(child, make_transform(Vec3::X));
    app.world
        .add_component(child, make_global_transform(Vec3::X));
    app.world.set_parent(child, body);
    app.update();
    assert!(has_collider(&app, child));

    app.world.set_component_enabled::<Collider3D>(child, false);
    app.update();
    assert!(!has_collider(&app, child));

    app.world.set_component_enabled::<Collider3D>(child, true);
    app.update();
    assert!(has_collider(&app, child));
}

#[test]
fn a_disabled_joint_leaves_the_simulation_and_returns_on_enable() {
    let mut app = ticking_app();
    let body_a = spawn_body(&mut app, Vec3::ZERO);
    let body_b = spawn_body(&mut app, Vec3::new(2.0, 0.0, 0.0));
    let joint = app.world.spawn();
    app.world.add_component(
        joint,
        Joint3D {
            body_a,
            body_b,
            joint_type: JointType3D::Fixed,
            anchor_a: Vec3::ZERO,
            anchor_b: Vec3::ZERO,
            break_force: None,
            break_torque: None,
            enable_collision: false,
            broken: false,
        },
    );
    app.update();
    app.update();
    assert!(has_joint(&app, joint));

    app.world.set_component_enabled::<Joint3D>(joint, false);
    app.update();
    assert!(!has_joint(&app, joint));

    app.world.set_component_enabled::<Joint3D>(joint, true);
    app.update();
    assert!(has_joint(&app, joint));
}
