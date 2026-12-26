use acacia_scripting_ffi::ffi::component_probe::managed_component_exists;

#[test]
fn registered_probe_exposes_2d_render_components() {
    crate::register();

    let mut world = acacia_ecs::World::new();
    world.register_component::<acacia_render2d::Camera2D>("Camera2D");
    world.register_component::<acacia_render2d::ParallaxLayer>("ParallaxLayer");
    world.register_component::<acacia_render2d::SortingGroup>("SortingGroup");
    world.register_component::<acacia_render2d::SpriteMask>("SpriteMask");
    let camera = world.spawn();
    world.add_component(camera, acacia_render2d::Camera2D::default());
    world.add_component(camera, acacia_render2d::ParallaxLayer::default());
    world.add_component(camera, acacia_render2d::SortingGroup::default());
    world.add_component(camera, acacia_render2d::SpriteMask::default());

    assert_eq!(managed_component_exists(&world, camera, 34), Some(true));
    assert_eq!(managed_component_exists(&world, camera, 87), Some(true));
    assert_eq!(managed_component_exists(&world, camera, 88), Some(true));
    assert_eq!(managed_component_exists(&world, camera, 89), Some(true));
}
