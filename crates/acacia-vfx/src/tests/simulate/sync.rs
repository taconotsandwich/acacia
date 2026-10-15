// ---------------------------------------------------------------------------
// A system the frame does not simulate still takes on its effect
// ---------------------------------------------------------------------------

#[test]
#[cfg(feature = "particles3d")]
fn a_system_that_does_not_simulate_reads_its_effect_parameters() {
    let id = AssetId::new();
    let mut effect = point_effect(4.0, 1.0);
    effect.parameters.push(crate::parameters::ParameterDecl::new(
        "scale",
        crate::parameters::ParameterValue::Float(2.0),
    ));
    let mut world = world_3d(id, &effect);
    let stopped = world.spawn();
    world.add_component(
        stopped,
        CpuParticleSystem3D::from_authored(AssetRef::new(id), 0, 0, false),
    );
    world.add_component(stopped, transform_3d(Vec3::ZERO));
    let disabled = spawn_emitter_3d(&mut world, id, Vec3::ZERO);
    world.set_component_enabled::<CpuParticleSystem3D>(disabled, false);
    let unplaced = world.spawn();
    world.add_component(unplaced, CpuParticleSystem3D::from_ref(AssetRef::new(id)));

    run_simulate_3d(&mut world);
    for (name, entity) in [
        ("stopped", stopped),
        ("disabled", disabled),
        ("without a transform", unplaced),
    ] {
        let emitter = emitter_3d(&world, entity);
        assert_eq!(
            emitter.parameter("scale"),
            Some(crate::parameters::ParameterValue::Float(2.0)),
            "{name}"
        );
        assert_eq!(emitter.particle_count(), 0, "{name} did not simulate");
    }
}

#[test]
#[cfg(feature = "particles3d")]
fn moving_while_disabled_is_not_distance_travelled() {
    let id = AssetId::new();
    let mut effect = point_effect(0.0, 10.0);
    effect.emission.rate_over_distance = ParticleValue::constant(1.0);
    let mut world = world_3d(id, &effect);
    let entity = spawn_emitter_3d(&mut world, id, Vec3::ZERO);
    run_simulate_3d(&mut world);
    assert_eq!(emitter_3d(&world, entity).particle_count(), 0);

    world.set_component_enabled::<CpuParticleSystem3D>(entity, false);
    *world
        .get_component_mut::<GlobalTransform3D>(entity)
        .expect("transform") = transform_3d(Vec3::new(50.0, 0.0, 0.0));
    run_simulate_3d(&mut world);
    world.set_component_enabled::<CpuParticleSystem3D>(entity, true);
    run_simulate_3d(&mut world);
    assert_eq!(
        emitter_3d(&world, entity).particle_count(),
        0,
        "the node moved while the system was disabled"
    );
}
