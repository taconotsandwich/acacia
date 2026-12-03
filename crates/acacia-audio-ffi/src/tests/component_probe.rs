#[cfg(feature = "dimension-3d")]
#[test]
fn component_probe_finds_the_3d_audio_source() {
    crate::register();
    let mut world = acacia_ecs::World::new();
    world.register_component::<acacia_audio_mixer::components::AudioSource3D>("AudioSource3D");
    let entity = world.spawn();
    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_exists(&world, entity, 1),
        Some(false)
    );

    world.add_component(entity, acacia_audio_mixer::components::AudioSource3D::default());
    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_exists(&world, entity, 1),
        Some(true)
    );
}

#[cfg(feature = "dimension-2d")]
#[test]
fn component_probe_finds_the_2d_audio_source() {
    crate::register();
    let mut world = acacia_ecs::World::new();
    world.register_component::<acacia_audio_mixer::components::AudioSource2D>("AudioSource2D");
    let entity = world.spawn();
    world.add_component(entity, acacia_audio_mixer::components::AudioSource2D::default());
    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_exists(&world, entity, 54),
        Some(true)
    );
}

#[test]
fn component_probe_finds_audio_room_and_portal() {
    crate::register();
    let mut world = acacia_ecs::World::new();
    world.register_component::<acacia_audio_spatial::AudioRoom>("AudioRoom");
    world.register_component::<acacia_audio_spatial::AudioPortal>("AudioPortal");
    let entity = world.spawn();
    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_exists(&world, entity, 84),
        Some(false)
    );
    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_exists(&world, entity, 85),
        Some(false)
    );
    world.add_component(entity, acacia_audio_spatial::AudioRoom::default());
    world.add_component(entity, acacia_audio_spatial::AudioPortal::default());
    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_exists(&world, entity, 84),
        Some(true)
    );
    assert_eq!(
        acacia_scripting_ffi::ffi::component_probe::managed_component_exists(&world, entity, 85),
        Some(true)
    );
}
