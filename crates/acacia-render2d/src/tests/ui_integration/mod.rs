use super::*;

#[test]
fn camera2d_provider_sanitizes_viewport() {
    let mut world = acacia_ecs::World::new();
    world.register_component::<Camera2D>("Camera2D");
    let camera = world.spawn();
    world.add_component(
        camera,
        Camera2D {
            viewport: [0.25, 0.0, 2.0, 1.0],
            ..Camera2D::default()
        },
    );

    let mut viewports = HashMap::new();
    camera2d_ui_viewports_into(&world, &mut viewports);

    assert_eq!(
        viewports.get(&camera),
        Some(&acacia_render::CameraViewport {
            x: 0.25,
            y: 0.0,
            width: 0.75,
            height: 1.0,
        })
    );
}

#[test]
fn camera2d_target_validator_matches_camera_component() {
    let mut world = acacia_ecs::World::new();
    world.register_component::<Camera2D>("Camera2D");
    let camera = world.spawn();
    let plain = world.spawn();
    world.add_component(camera, Camera2D::default());

    assert!(is_camera2d_target(&world, camera));
    assert!(!is_camera2d_target(&world, plain));
}
