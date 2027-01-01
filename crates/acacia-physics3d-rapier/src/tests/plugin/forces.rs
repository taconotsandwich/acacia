use super::*;

#[test]
fn mass_override_preserves_angular_response_to_force_at_point() {
    let mut app = make_app();
    app.add_resource(FixedTimestep {
        fixed_delta_secs: DEFAULT_FIXED_DELTA_SECS,
        delta_secs: DEFAULT_FIXED_DELTA_SECS,
        max_iterations: 1,
        ..FixedTimestep::new()
    });
    let entity = app.world.spawn();
    app.world.insert(
        entity,
        Rigidbody3D::default()
            .with_gravity_scale(0.0)
            .unwrap()
            .with_angular_damping(0.0)
            .unwrap()
            .with_mass_override(Some(1.0))
            .unwrap(),
    );
    app.world.insert(entity, box_collider(Vector3::splat(0.5)));
    app.world.insert(entity, make_transform(Vector3::ZERO));
    app.world.insert(entity, make_global_transform(Vector3::ZERO));
    app.update();
    app.world
        .resource_mut::<ForceBuffer3D>()
        .add_force_at_point(entity, Vector3::UNIT_Y * 60.0, Vector3::UNIT_X);
    app.update();
    let physics = app.world.resource::<PhysicsWorld3D>();
    assert!((physics.mass(entity).unwrap() - 1.0).abs() < 1.0e-4);
    assert!(physics.angular_velocity(entity).unwrap().length() > 0.001);
}
