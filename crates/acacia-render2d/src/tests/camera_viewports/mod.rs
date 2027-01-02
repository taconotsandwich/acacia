use super::*;
use acacia_core::Vector2Int;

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
    viewports_into(&world, &mut viewports);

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

    assert!(is_target(&world, camera));
    assert!(!is_target(&world, plain));
}

#[test]
fn camera2d_provider_reports_letterboxed_active_viewport_for_pixel_perfect_cameras() {
    let mut world = acacia_ecs::World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.insert_resource(crate::ScreenSize::new(64, 48));
    world.insert_resource(crate::PixelsPerUnit::new(1.0));
    let camera = world.spawn();
    world.add_component(
        camera,
        Camera2D::default()
            .with_scaling_mode(crate::PixelScalingMode::PixelPerfectViewport)
            .with_reference_resolution(Vector2Int::new(16, 8))
            .expect("valid reference resolution")
            .with_framing_mode(crate::PixelFramingMode::Letterbox),
    );

    let mut viewports = HashMap::new();
    viewports_into(&world, &mut viewports);

    assert_eq!(
        viewports.get(&camera),
        Some(&acacia_render::CameraViewport {
            x: 0.0,
            y: 8.0 / 48.0,
            width: 1.0,
            height: 32.0 / 48.0,
        })
    );
}
