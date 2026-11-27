use acacia_ecs::GlobalTransform3D;
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_render::CameraClearMode;
use acacia_render3d::Camera3D;
use acacia_rendering_editor::viewport::ViewportRenderer;

#[test]
fn explicit_capture_drains_the_previous_frame_before_reading_current_pixels() {
    let mut renderer = ViewportRenderer::new(64, 64);
    assert!(
        renderer.gpu_ready(),
        "current-frame capture requires a GPU adapter"
    );
    let camera = renderer.app.world.spawn();
    renderer.app.world.add_component(
        camera,
        Camera3D {
            clear_mode: CameraClearMode::SolidColor,
            clear_color: [1.0, 0.0, 0.0, 1.0],
            ..Default::default()
        },
    );
    renderer
        .app
        .world
        .add_component(camera, GlobalTransform3D::default());
    renderer.render_runtime();
    assert!(renderer.has_pending_readback());
    renderer
        .app
        .world
        .get_component_mut::<Camera3D>(camera)
        .unwrap()
        .clear_color = [0.0, 1.0, 0.0, 1.0];
    let green = renderer
        .capture_frame(
            ViewportSurfaceKind::RuntimeGameView,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    assert_eq!(green.len(), 64 * 64 * 4);
    assert!(
        green
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[1] > pixel[0]),
        "capture must not return the pending red frame"
    );
    assert!(!renderer.has_pending_readback());
    assert_eq!(renderer.completed_readbacks, 2);
    renderer
        .app
        .world
        .get_component_mut::<Camera3D>(camera)
        .unwrap()
        .clear_color = [0.0, 0.0, 1.0, 1.0];
    let blue = renderer
        .capture_frame(
            ViewportSurfaceKind::RuntimeGameView,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    assert!(
        blue.as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[2] > pixel[1])
    );
    assert_eq!(renderer.completed_readbacks, 3);
}

/// The editor frame renders from the editor camera alone. A world camera
/// that outranks it, including one that appears after the world loaded,
/// stays out of the editor frame.
#[test]
fn editor_frame_renders_only_the_editor_camera() {
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(64, 64, gpu);
    let camera = renderer.app.world.spawn();
    renderer.app.world.add_component(
        camera,
        Camera3D {
            priority: 2000,
            clear_mode: CameraClearMode::SolidColor,
            clear_color: [1.0, 0.0, 0.0, 1.0],
            ..Default::default()
        },
    );
    renderer
        .app
        .world
        .add_component(camera, GlobalTransform3D::default());

    let pixels = renderer
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();

    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| !(pixel[0] > 200 && pixel[1] < 50 && pixel[2] < 50)),
        "the world camera must not draw into the editor frame"
    );
}
