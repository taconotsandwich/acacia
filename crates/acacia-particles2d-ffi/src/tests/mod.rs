use acacia_ecs::World;

#[test]
fn component_probe_finds_both_2d_particle_backends() {
    crate::register();
    let mut world = World::new();
    world.register_component::<acacia_particles2d::CpuParticleSystem2D>("CpuParticleSystem2D");
    world.register_component::<acacia_particles2d::GpuParticleSystem2D>("GpuParticleSystem2D");
    let entity = world.spawn();
    world.add_component(entity, acacia_particles2d::GpuParticleSystem2D::default());

    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_exists(&world, entity, 67),
        Some(true)
    );
    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_first(&world, entity, 8),
        Some(67)
    );
}
