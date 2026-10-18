use super::*;

#[test]
fn camera3d_sources_into_skips_disabled_camera3d() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let disabled = world.spawn();
    world.add_component(
        disabled,
        Camera3D {
            ..Camera3D::default()
        },
    );

    world.set_component_enabled::<Camera3D>(disabled, false);
    let mut sources = Vec::new();
    camera3d_sources_into(&world, &mut sources);
    assert!(sources.is_empty());
}

#[test]
fn camera3d_sources_into_skips_inactive_camera3d() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<acacia_ecs::hierarchy::Parent>("Parent");
    world.register_component::<acacia_ecs::hierarchy::Children>("Children");
    let root = world.spawn();
    let camera = world.spawn();
    world.add_component(camera, Camera3D::default());
    world.set_parent(camera, root);
    world.set_active(root, false);

    let mut sources = Vec::new();
    camera3d_sources_into(&world, &mut sources);
    assert!(sources.is_empty());
}
