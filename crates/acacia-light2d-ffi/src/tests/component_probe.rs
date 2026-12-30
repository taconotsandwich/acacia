use acacia_scripting_ffi::ffi::component_probe::managed_component_exists;

#[test]
fn registered_probe_exposes_2d_lighting_components() {
    crate::register();
    let mut world = acacia_ecs::World::new();
    world.register_component::<acacia_light2d::PointLight2D>("PointLight2D");
    world.register_component::<acacia_light2d::SpotLight2D>("SpotLight2D");
    let entity = world.spawn();
    world.add_component(entity, acacia_light2d::PointLight2D::default());
    world.add_component(entity, acacia_light2d::SpotLight2D::default());

    assert_eq!(managed_component_exists(&world, entity, 37), Some(true));
    assert_eq!(managed_component_exists(&world, entity, 98), Some(true));
}
