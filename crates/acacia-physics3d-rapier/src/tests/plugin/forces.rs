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
        Rigidbody3D {
            gravity_scale: 0.0,
            angular_damping: 0.0,
            mass_override: Some(1.0),
            ..Rigidbody3D::default()
        },
    );
    app.world
        .insert(entity, Collider3D::cuboid(Vec3::splat(0.5)));
    app.world.insert(entity, make_transform(Vec3::ZERO));
    app.world.insert(entity, make_global_transform(Vec3::ZERO));
    app.update();
    app.world
        .resource_mut::<ForceBuffer3D>()
        .add_force_at_point(entity, Vec3::Y * 60.0, Vec3::X);
    app.update();
    let physics = app.world.resource::<PhysicsWorld3D>();
    assert!((physics.get_mass(entity).unwrap() - 1.0).abs() < 1.0e-4);
    assert!(physics.get_angular_velocity(entity).unwrap().length() > 0.001);
}
