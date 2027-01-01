use acacia_core::Entity;
use acacia_physics_core::CharacterMotionBuffer3D;
use acacia_physics3d::{Joint3D, JointKind3D};

use super::*;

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
    let entity = spawn_body(&mut app, Vector3::ZERO);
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
fn a_body_that_loses_its_collider_component_loses_its_collider() {
    let mut app = ticking_app();
    let entity = spawn_body(&mut app, Vector3::ZERO);
    app.update();
    assert!(has_collider(&app, entity));

    app.world.remove_component::<Collider3D>(entity);
    app.update();

    assert!(
        !has_collider(&app, entity),
        "the collider of a removed component must leave the simulation"
    );
    assert!(has_body(&app, entity), "the body keeps simulating");
}

#[test]
fn a_disabled_child_collider_leaves_the_simulation() {
    let mut app = ticking_app();
    let body = spawn_body(&mut app, Vector3::ZERO);
    let child = app.world.spawn();
    app.world.add_component(child, sphere_collider(0.25));
    app.world.add_component(child, make_transform(Vector3::UNIT_X));
    app.world.add_component(child, make_global_transform(Vector3::UNIT_X));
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
    let body_a = spawn_body(&mut app, Vector3::ZERO);
    let body_b = spawn_body(&mut app, Vector3::new(2.0, 0.0, 0.0));
    let joint = app.world.spawn();
    app.world.add_component(
        joint,
        Joint3D::default()
            .with_body_a(body_a)
            .with_body_b(body_b)
            .with_kind(JointKind3D::Fixed)
            .unwrap(),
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

fn spawn_fixed_joint(app: &mut App, body_a: Entity, body_b: Entity) -> Entity {
    let joint = app.world.spawn();
    app.world.add_component(
        joint,
        Joint3D::default()
            .with_body_a(body_a)
            .with_body_b(body_b)
            .with_kind(JointKind3D::Fixed)
            .unwrap(),
    );
    joint
}

fn joint_count(app: &App) -> usize {
    app.world.resource::<PhysicsWorld3D>().joint_count()
}

#[test]
fn a_despawned_joint_leaves_the_simulation_and_the_one_beside_it_stays() {
    let mut app = ticking_app();
    let body_a = spawn_body(&mut app, Vector3::ZERO);
    let body_b = spawn_body(&mut app, Vector3::new(2.0, 0.0, 0.0));
    let body_c = spawn_body(&mut app, Vector3::new(4.0, 0.0, 0.0));
    let despawned = spawn_fixed_joint(&mut app, body_a, body_b);
    let kept = spawn_fixed_joint(&mut app, body_b, body_c);
    app.update();
    app.update();
    assert_eq!(joint_count(&app), 2);

    app.world.despawn(despawned);
    app.update();

    assert!(!has_joint(&app, despawned));
    assert!(has_joint(&app, kept));
    assert_eq!(joint_count(&app), 1);
    assert!(has_body(&app, body_a), "the joint's bodies keep simulating");
    assert!(has_body(&app, body_b));
}

#[test]
fn an_entity_that_loses_its_joint_component_leaves_the_simulation() {
    let mut app = ticking_app();
    let body_a = spawn_body(&mut app, Vector3::ZERO);
    let body_b = spawn_body(&mut app, Vector3::new(2.0, 0.0, 0.0));
    let joint = spawn_fixed_joint(&mut app, body_a, body_b);
    app.update();
    app.update();
    assert_eq!(joint_count(&app), 1);

    app.world.remove_component::<Joint3D>(joint);
    app.update();

    assert!(!has_joint(&app, joint));
    assert_eq!(joint_count(&app), 0);
}

#[test]
fn a_disabled_character_controller_reports_no_motion_or_contact() {
    let mut app = ticking_app();
    let floor = app.world.spawn();
    app.world
        .add_component(floor, Rigidbody3D::default().with_body_type(BodyType::Static));
    app.world
        .add_component(floor, box_collider(Vector3::new(10.0, 1.0, 10.0)));
    app.world
        .add_component(floor, make_transform(Vector3::new(0.0, -1.0, 0.0)));
    app.world
        .add_component(floor, make_global_transform(Vector3::new(0.0, -1.0, 0.0)));
    let character = app.world.spawn();
    app.world.add_component(character, CharacterController3D::default());
    app.world
        .add_component(character, make_transform(Vector3::new(0.0, 0.8, 0.0)));
    app.world
        .add_component(character, make_global_transform(Vector3::new(0.0, 0.8, 0.0)));
    app.update();

    app.world
        .resource_mut::<CharacterMotionBuffer3D>()
        .move_by(character, Vector3::new(0.5, 0.0, 0.0));
    app.update();
    {
        let controller = app.world.get_component::<CharacterController3D>(character).unwrap();
        assert!(controller.is_grounded());
        assert!(controller.velocity().x > 0.4, "{:?}", controller.velocity());
    }

    app.world
        .set_component_enabled::<CharacterController3D>(character, false);
    app.update();
    let controller = app.world.get_component::<CharacterController3D>(character).unwrap();
    assert_eq!(controller.velocity(), Vector3::ZERO);
    assert!(!controller.is_grounded());
    assert_eq!(controller.ground_normal(), Vector3::ZERO);
    assert_eq!(controller.ground_entity(), None);
}
