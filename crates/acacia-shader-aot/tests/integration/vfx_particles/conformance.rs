use super::*;

#[test]
fn a_replaced_gpu_component_starts_with_an_empty_pool() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = library(&gpu);
    let mut effect = fountain(SimulationSpace::World);
    effect.emission.rate_over_time = ParticleValue::constant(0.0);
    effect.initial.lifetime = ParticleValue::constant(10.0);
    let (mut app, entity) = fixture(
        &gpu,
        &shaders,
        &effect,
        ParticleBackend::Gpu,
        GlobalTransform3D::identity(),
    );
    let effect_ref = {
        let emitter = app
            .world
            .get_component_mut::<GpuParticleSystem3D>(entity)
            .unwrap();
        emitter.emit(50);
        emitter.effect
    };
    for _ in 0..4 {
        step(&mut app);
    }
    assert_eq!(
        acacia_vfx::unstable::read_gpu_particles(&app.world, entity)
            .unwrap()
            .len(),
        50
    );
    app.world.remove_component::<GpuParticleSystem3D>(entity);
    let mut replacement = GpuParticleSystem3D::from_ref(effect_ref);
    replacement.emit_with(2, EmitParams3D::new().with_position(Vec3::splat(90.0)));
    app.world.add_component(entity, replacement);
    step(&mut app);
    let particles = acacia_vfx::unstable::read_gpu_particles(&app.world, entity).unwrap();
    assert_eq!(particles.len(), 2);
    assert!(particles.iter().all(|particle| particle.position.x > 80.0));
}
