use super::*;
use acacia_core::engine::ToGlam;

fn physics(app: &mut App) -> acacia_ecs::MutRef<'_, PhysicsWorld3D> {
    app.world.resource_mut::<PhysicsWorld3D>()
}

fn pose(app: &App, entity: Entity) -> (Vector3, Quaternion) {
    let transform = app.world.get_component::<WorldTransform3D>(entity).unwrap();
    (transform.position(), transform.rotation())
}

/// A kinematic body at the origin that a first update has built.
fn built_kinematic(app: &mut App) -> Entity {
    let entity = spawn_body(app, Vector3::ZERO);
    app.world
        .add_component(entity, Rigidbody3D::default().with_body_type(BodyType::Kinematic));
    app.update();
    assert!(physics(app).has_body(entity));
    entity
}

/// Place the node at `position` the way a script's transform write does.
fn teleport(app: &mut App, entity: Entity, position: Vector3) {
    app.world
        .get_component_mut::<Transform3D>(entity)
        .unwrap()
        .set_local_position(position);
    *app.world.get_component_mut::<WorldTransform3D>(entity).unwrap() = make_global_transform(position);
}

#[test]
fn a_kinematic_move_of_a_built_body_reaches_its_target_on_the_next_step() {
    let mut app = ticking_app();
    let entity = built_kinematic(&mut app);
    let target = Vector3::new(1.0, 2.0, 3.0);
    let turn = Quaternion::create_from_axis_angle(Vector3::UNIT_Y, std::f32::consts::FRAC_PI_2);

    physics(&mut app).move_position(entity, target);
    physics(&mut app).move_rotation(entity, turn);
    app.update();

    let (position, rotation) = pose(&app, entity);
    assert_eq!(position, target);
    assert!(rotation.to_glam().abs_diff_eq(turn.to_glam(), 1e-5));
}

#[test]
fn a_kinematic_move_reaches_its_target_when_the_same_tick_moves_the_transform() {
    let mut app = ticking_app();
    let entity = built_kinematic(&mut app);
    let target = Vector3::new(1.0, 2.0, 3.0);

    physics(&mut app).move_position(entity, target);
    teleport(&mut app, entity, Vector3::new(-4.0, 0.0, 0.0));
    app.update();

    assert_eq!(pose(&app, entity).0, target);
}

#[test]
fn a_kinematic_move_reaches_its_target_when_the_same_tick_changes_a_body_setting() {
    let mut app = ticking_app();
    let entity = built_kinematic(&mut app);
    let target = Vector3::new(1.0, 2.0, 3.0);

    physics(&mut app).move_position(entity, target);
    app.world
        .get_component_mut::<Rigidbody3D>(entity)
        .unwrap()
        .set_linear_damping(0.5)
        .unwrap();
    app.update();

    assert_eq!(pose(&app, entity).0, target);
}

#[test]
fn a_kinematic_move_is_asked_once_so_a_later_transform_write_holds() {
    let mut app = ticking_app();
    let entity = built_kinematic(&mut app);
    physics(&mut app).move_position(entity, Vector3::new(1.0, 2.0, 3.0));
    app.update();

    let placed = Vector3::new(-4.0, 0.0, 0.0);
    teleport(&mut app, entity, placed);
    app.update();

    assert_eq!(pose(&app, entity).0, placed);
}

#[test]
fn a_teleport_moves_the_bodies_of_the_node_and_its_children_at_once() {
    use acacia_ecs::{Children, Parent};

    let mut app = ticking_app();
    let parent = built_kinematic(&mut app);
    let child = spawn_body(&mut app, Vector3::new(2.0, 0.0, 0.0));
    app.world
        .add_component(child, Rigidbody3D::default().with_body_type(BodyType::Kinematic));
    app.world.add_component(child, Parent(parent));
    app.world
        .add_component(parent, Children(smallvec::SmallVec::from_slice(&[child])));
    app.update();

    physics(&mut app).move_position(parent, Vector3::new(1.0, 2.0, 3.0));
    let target = Vector3::new(-30.0, 15.0, 4.0);
    app.world
        .teleport_transform_3d(parent, Transform3D::identity().with_local_position(target))
        .unwrap();

    assert_eq!(physics(&mut app).body_pose(parent).unwrap().0, target);
    assert_eq!(
        physics(&mut app).body_pose(child).unwrap().0,
        target + Vector3::new(2.0, 0.0, 0.0)
    );

    app.update();
    assert_eq!(pose(&app, parent).0, target);
}

#[test]
fn a_teleport_moves_a_collider_without_a_rigidbody() {
    let mut app = ticking_app();
    let entity = spawn_body(&mut app, Vector3::ZERO);
    app.world.remove_component::<Rigidbody3D>(entity);
    app.update();

    let target = Vector3::new(5.0, 0.0, 0.0);
    app.world
        .teleport_transform_3d(entity, Transform3D::identity().with_local_position(target))
        .unwrap();

    assert_eq!(physics(&mut app).body_pose(entity).unwrap().0, target);
}
