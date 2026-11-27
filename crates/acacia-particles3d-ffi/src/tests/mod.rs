use acacia_ecs::World;

#[test]
fn particle_system_is_not_a_renderer() {
    crate::register();
    let mut world = World::new();
    world.register_component::<acacia_particles3d::CpuParticleSystem3D>("CpuParticleSystem3D");
    let entity = world.spawn();
    world.add_component(entity, acacia_particles3d::CpuParticleSystem3D::default());

    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_exists(&world, entity, 31),
        Some(true)
    );
    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_count(&world, entity, 7),
        Some(0)
    );
    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_first(&world, entity, 7),
        None
    );
}

#[test]
fn particle_system_base_finds_either_backend() {
    crate::register();
    let mut world = World::new();
    world.register_component::<acacia_particles3d::CpuParticleSystem3D>("CpuParticleSystem3D");
    world.register_component::<acacia_particles3d::GpuParticleSystem3D>("GpuParticleSystem3D");
    let entity = world.spawn();
    world.add_component(entity, acacia_particles3d::GpuParticleSystem3D::default());

    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_exists(&world, entity, 66),
        Some(true)
    );
    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_first(&world, entity, 9),
        Some(66)
    );

    world.add_component(entity, acacia_particles3d::CpuParticleSystem3D::default());
    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_count(&world, entity, 9),
        Some(2)
    );
    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_first(&world, entity, 9),
        Some(31)
    );
}
