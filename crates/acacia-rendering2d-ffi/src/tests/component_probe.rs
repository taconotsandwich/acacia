use acacia_scripting_ffi::ffi::component_probe::managed_component_exists;

#[test]
fn registered_probe_exposes_2d_render_components() {
    crate::register();

    let mut world = acacia_ecs::World::new();
    world.register_component::<acacia_render2d::Camera2D>("Camera2D");
    world.register_component::<acacia_render2d::ParallaxLayer>("ParallaxLayer");
    let camera = world.spawn();
    world.add_component(camera, acacia_render2d::Camera2D::default());
    world.add_component(camera, acacia_render2d::ParallaxLayer::default());

    assert_eq!(managed_component_exists(&world, camera, 34), Some(true));
    assert_eq!(managed_component_exists(&world, camera, 87), Some(true));
}
