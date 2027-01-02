use super::*;
use acacia_core::engine::EntityBits;

#[test]
fn angular_velocity_reports_body_spin_and_none_for_missing_entity() {
    let mut backend = RapierBackend2D::new();
    let missing = Entity::new(99, 1);
    assert_eq!(backend.angular_velocity(missing), None);

    let entity = Entity::new(1, 1);
    backend.sync_entity(entity, &Rigidbody2D::default(), Vector2::ZERO, 0.0, Some(&circle(0.5)));
    assert_eq!(backend.angular_velocity(entity), Some(0.0));

    backend.set_angular_velocity(entity, 2.5);
    let ang_vel = backend
        .angular_velocity(entity)
        .expect("synced body should report angular velocity");
    assert!(
        (ang_vel - 2.5).abs() < 1e-5,
        "expected angular velocity 2.5, got {ang_vel}"
    );
}

#[test]
fn built_collider_carries_every_collider_property() {
    use acacia_core::CombineMode;
    use rapier2d::dynamics::CoefficientCombineRule;

    let collider = circle(0.5)
        .with_is_trigger(true)
        .with_density(2.5)
        .unwrap()
        .with_contact_skin(0.02)
        .unwrap()
        .with_offset(Vector2::new(1.0, -2.0))
        .unwrap()
        .with_friction(0.8)
        .unwrap()
        .with_restitution(0.4)
        .unwrap()
        .with_friction_combine(CombineMode::Minimum)
        .with_restitution_combine(CombineMode::Maximum)
        .with_filter(acacia_ecs::CollisionFilter::new(4, 8));
    let built = build_rapier_collider(&collider).expect("a circle has a rapier shape");

    assert_eq!(built.shape().as_ball().map(|ball| ball.radius), Some(0.5));
    assert!(built.is_sensor());
    assert_eq!(built.density(), 2.5);
    assert_eq!(built.contact_skin(), 0.02);
    let offset = built.translation();
    assert_eq!(Vector2::new(offset.x, offset.y), Vector2::new(1.0, -2.0));
    assert_eq!(built.friction(), 0.8);
    assert_eq!(built.restitution(), 0.4);
    assert_eq!(built.friction_combine_rule(), CoefficientCombineRule::Min);
    assert_eq!(built.restitution_combine_rule(), CoefficientCombineRule::Max);
    assert_eq!(built.collision_groups().memberships.bits(), 4);
    assert_eq!(built.collision_groups().filter.bits(), 8);
}

#[test]
fn child_collider_sits_at_its_offset_plus_local_position_and_follows_property_changes() {
    let mut backend = RapierBackend2D::new();
    let parent = Entity::new(1, 1);
    let child = Entity::new(2, 1);
    backend.sync_entity(parent, &Rigidbody2D::default(), Vector2::ZERO, 0.0, None);

    let local_position = Vector2::new(1.0, 0.0);
    backend.sync_child_collider(
        child,
        parent,
        &circle(0.5).with_offset(Vector2::new(0.0, 1.0)).unwrap(),
        local_position,
        0.0,
    );
    let handle = backend.lookup_collider(child).expect("the child collider is attached");
    let attached = backend.collider(child).expect("the child collider is attached");
    let pose = attached.position_wrt_parent().expect("the child collider has a parent");
    assert_eq!(
        Vector2::new(pose.translation.x, pose.translation.y),
        Vector2::new(1.0, 1.0)
    );
    assert!(!attached.is_sensor());

    let changed = circle(0.5)
        .with_offset(Vector2::new(0.0, 2.0))
        .unwrap()
        .with_filter(acacia_ecs::CollisionFilter::new(4, 8))
        .with_is_trigger(true)
        .with_friction(0.9)
        .unwrap()
        .with_restitution(0.3)
        .unwrap();
    backend.sync_child_collider(child, parent, &changed, local_position, 0.0);

    assert_eq!(
        backend.lookup_collider(child),
        Some(handle),
        "a re-sync onto the same parent keeps the rapier collider"
    );
    let updated = backend.collider(child).expect("the child collider stays attached");
    let pose = updated.position_wrt_parent().expect("the child collider has a parent");
    assert_eq!(
        Vector2::new(pose.translation.x, pose.translation.y),
        Vector2::new(1.0, 2.0)
    );
    assert!(updated.is_sensor());
    assert_eq!(updated.friction(), 0.9);
    assert_eq!(updated.restitution(), 0.3);
    assert_eq!(updated.collision_groups().memberships.bits(), 4);
    assert_eq!(updated.collision_groups().filter.bits(), 8);
}

#[test]
fn kinematic_move_position_and_rotation_drive_next_step_pose() {
    use acacia_core::BodyType;
    use std::f32::consts::FRAC_PI_4;

    let mut backend = RapierBackend2D::new();
    let entity = Entity::new(7, 1);
    backend.sync_entity(
        entity,
        &Rigidbody2D::default().with_body_type(BodyType::Kinematic),
        Vector2::new(1.0, 2.0),
        0.0,
        Some(&circle(0.5)),
    );

    backend.move_position(entity, Vector2::new(6.0, -4.0));
    backend.move_rotation(entity, FRAC_PI_4);
    backend.step(0.1, Vector2::ZERO);

    let (pos, angle) = backend.body_pose(entity).expect("kinematic body exists");
    assert!(
        (pos - Vector2::new(6.0, -4.0)).length() < 1e-4,
        "expected kinematic position (6, -4), got {pos:?}"
    );
    assert!(
        (angle - FRAC_PI_4).abs() < 1e-4,
        "expected kinematic angle FRAC_PI_4, got {angle}"
    );
}
