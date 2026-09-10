use std::time::Duration;

use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_render::CameraClearMode;
use acacia_render3d::Camera3D;

use super::*;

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
        .capture_frame(ViewportSurfaceKind::RuntimeGameView, Duration::from_secs(2))
        .unwrap();
    assert_eq!(green.len(), 64 * 64 * 4);
    assert!(
        green.chunks_exact(4).all(|pixel| pixel[1] > pixel[0]),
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
        .capture_frame(ViewportSurfaceKind::RuntimeGameView, Duration::from_secs(2))
        .unwrap();
    assert!(blue.chunks_exact(4).all(|pixel| pixel[2] > pixel[1]));
    assert_eq!(renderer.completed_readbacks, 3);
}

#[test]
fn expired_capture_does_not_render_or_return_the_cached_frame() {
    let mut renderer = ViewportRenderer::new(8, 8);
    renderer.last_frame = vec![123; 8 * 8 * 4];
    let previous = renderer.last_frame.clone();
    let error = renderer
        .capture_frame(ViewportSurfaceKind::EditorWorld, Duration::ZERO)
        .unwrap_err();
    assert!(error.contains("timeout"));
    assert_eq!(renderer.last_frame, previous);
    assert_eq!(renderer.completed_readbacks, 0);
    assert!(!renderer.has_pending_readback());
}

#[test]
fn failed_or_unavailable_renderers_cannot_report_cached_pixels_as_a_capture() {
    let mut renderer = ViewportRenderer::new(8, 8);
    renderer.last_frame = vec![123; 8 * 8 * 4];
    renderer.poisoned = true;
    let error = renderer
        .capture_frame(ViewportSurfaceKind::EditorWorld, Duration::from_secs(2))
        .unwrap_err();
    assert!(error.contains("engine failure"));
    renderer.poisoned = false;
    for state in [ViewportGpuState::Unavailable, ViewportGpuState::Lost] {
        renderer.gpu_state = state;
        let error = renderer
            .capture_frame(ViewportSurfaceKind::EditorWorld, Duration::from_secs(2))
            .unwrap_err();
        assert!(error.contains("GPU device"));
        assert_eq!(renderer.completed_readbacks, 0);
    }
}
