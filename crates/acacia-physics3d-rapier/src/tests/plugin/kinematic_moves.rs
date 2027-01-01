use super::*;
use acacia_core::engine::{ToGlam, ToScript};

fn physics(app: &mut App) -> acacia_ecs::MutRef<'_, PhysicsWorld3D> {
    app.world.resource_mut::<PhysicsWorld3D>()
}

fn pose(app: &App, entity: Entity) -> (Vec3, Quat) {
    let transform = app.world.get_component::<WorldTransform3D>(entity).unwrap();
    (transform.position().to_glam(), transform.rotation().to_glam())
}

/// A kinematic body at the origin that a first update has built.
fn built_kinematic(app: &mut App) -> Entity {
    let entity = spawn_body(app, Vec3::ZERO);
    app.world
        .add_component(entity, Rigidbody3D::default().with_body_type(BodyType::Kinematic));
    app.update();
    assert!(physics(app).has_body(entity));
    entity
}

/// Place the node at `position` the way a script's transform write does.
fn teleport(app: &mut App, entity: Entity, position: Vec3) {
    app.world
        .get_component_mut::<Transform3D>(entity)
        .unwrap()
        .set_local_position(position.to_script());
    *app.world.get_component_mut::<WorldTransform3D>(entity).unwrap() = make_global_transform(position);
}

#[test]
fn a_kinematic_move_of_a_built_body_reaches_its_target_on_the_next_step() {
    let mut app = ticking_app();
    let entity = built_kinematic(&mut app);
    let target = Vec3::new(1.0, 2.0, 3.0);
    let turn = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);

    physics(&mut app).move_position(entity, target);
    physics(&mut app).move_rotation(entity, turn);
    app.update();

    let (position, rotation) = pose(&app, entity);
    assert_eq!(position, target);
    assert!(rotation.abs_diff_eq(turn, 1e-5));
}

#[test]
fn a_kinematic_move_reaches_its_target_when_the_same_tick_moves_the_transform() {
    let mut app = ticking_app();
    let entity = built_kinematic(&mut app);
    let target = Vec3::new(1.0, 2.0, 3.0);

    physics(&mut app).move_position(entity, target);
    teleport(&mut app, entity, Vec3::new(-4.0, 0.0, 0.0));
    app.update();

    assert_eq!(pose(&app, entity).0, target);
}

#[test]
fn a_kinematic_move_reaches_its_target_when_the_same_tick_changes_a_body_setting() {
    let mut app = ticking_app();
    let entity = built_kinematic(&mut app);
    let target = Vec3::new(1.0, 2.0, 3.0);

    physics(&mut app).move_position(entity, target);
    app.world
        .get_component_mut::<Rigidbody3D>(entity)
        .unwrap()
        .set_linear_damping(0.5);
    app.update();

    assert_eq!(pose(&app, entity).0, target);
}

#[test]
fn a_kinematic_move_is_asked_once_so_a_later_transform_write_holds() {
    let mut app = ticking_app();
    let entity = built_kinematic(&mut app);
    physics(&mut app).move_position(entity, Vec3::new(1.0, 2.0, 3.0));
    app.update();

    let placed = Vec3::new(-4.0, 0.0, 0.0);
    teleport(&mut app, entity, placed);
    app.update();

    assert_eq!(pose(&app, entity).0, placed);
}
