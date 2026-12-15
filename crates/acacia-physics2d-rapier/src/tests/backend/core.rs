use super::*;

#[test]
fn angular_velocity_reports_body_spin_and_none_for_missing_entity() {
    let mut backend = RapierBackend2D::new();
    let missing = Entity::new(99, 1);
    assert_eq!(backend.angular_velocity(missing), None);

    let entity = Entity::new(1, 1);
    backend.sync_entity(
        entity,
        &Rigidbody2D::default(),
        Vec2::ZERO,
        0.0,
        Some(&Collider2D::circle(0.5)),
        None,
    );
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
