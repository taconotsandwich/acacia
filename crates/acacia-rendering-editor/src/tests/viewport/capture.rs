#[cfg(feature = "rendering2d-test-support")]
use acacia_core::Vector2;
#[cfg(test)]
use std::time::Duration;

#[cfg(test)]
use acacia_editor::viewport::ViewportSurfaceKind;

use super::*;

#[test]
fn expired_capture_does_not_render_or_return_the_cached_frame() {
    let mut renderer = ViewportRenderer::new(8, 8);
    renderer.last_frame = vec![123; 8 * 8 * 4];
    let previous = renderer.last_frame.clone();
    let error = renderer
        .capture_frame(ViewportSurfaceKind::EditorWorld, Duration::ZERO)
        .unwrap_err();
    assert!(matches!(error, ViewportError::CaptureTimeout), "{error}");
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
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap_err();
    assert!(matches!(error, ViewportError::EngineFailure), "{error}");
    renderer.poisoned = false;
    for state in [ViewportGpuState::Unavailable, ViewportGpuState::Lost] {
        renderer.gpu_state = state;
        let error = renderer
            .capture_frame(
                ViewportSurfaceKind::EditorWorld,
                acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
            )
            .unwrap_err();
        assert!(matches!(error, ViewportError::GpuUnavailable), "{error}");
        assert_eq!(renderer.completed_readbacks, 0);
    }
}

#[cfg(feature = "rendering2d-test-support")]
pub fn counter_atlas(renderer: &mut ViewportRenderer) -> Handle<acacia_render2d::TextureAtlas> {
    use acacia_gpu::TextureStore;
    use acacia_rhi::{Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages};
    let gpu = renderer
        .app
        .world
        .get_resource::<acacia_gpu::GpuDevice>()
        .unwrap()
        .clone();
    let texture = renderer.app.world.resource_mut::<TextureStore>().create(
        &gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: 256,
                height: 256,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8Unorm,
            TextureUsages::TEXTURE_BINDING,
        )
        .with_label("profiler counter atlas"),
    );
    let atlas = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&atlas);
    acacia_loader::engine::handle_set_loaded(
        &atlas,
        acacia_render2d::engine::texture_atlas_from_data(acacia_render2d::engine::TextureAtlasData {
            width: 256,
            height: 256,
            gpu_texture: Some(texture),
            ..Default::default()
        }),
    );
    atlas
}

#[cfg(feature = "rendering2d-test-support")]
pub fn counter_sprite(renderer: &mut ViewportRenderer) -> acacia_render2d::SpriteRenderer {
    let sprite = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&sprite);
    acacia_loader::engine::handle_set_loaded(
        &sprite,
        acacia_render2d::engine::sprite_from_atlas(
            counter_atlas(renderer),
            acacia_core::Rect::from_min_max(Vector2::ZERO, Vector2::splat(64.0)),
            Vec2::splat(0.5),
            100.0,
        ),
    );
    acacia_render2d::engine::sprite_renderer_from_handle(sprite)
}

#[cfg(feature = "rendering3d-test-support")]
pub mod camera_effects;
pub mod convergence;

#[test]
fn capture_readiness_device_loss_and_pending_frame_report_cpu_state() {
    use acacia_editor_host::world_view::WorldView;
    let mut renderer = ViewportRenderer::new_without_gpu(32, 32);
    assert!(renderer.capture_assets_ready().unwrap());
    assert!(!<ViewportRenderer as WorldView>::has_pending_readback(&renderer));
    assert_eq!(<ViewportRenderer as WorldView>::poll_pending_frame(&mut renderer), None);
    assert!(renderer.apply_device_loss(true));
    assert_eq!(renderer.gpu_state(), ViewportGpuState::Lost);
}

#[test]
fn detect_device_loss_returns_false_without_lost_device() {
    let mut renderer = ViewportRenderer::new_without_gpu(32, 32);
    let target = renderer.target.clone();
    let error = renderer
        .render_to_target(ViewportSurfaceKind::EditorWorld, target)
        .unwrap_err();
    assert!(
        matches!(error, ViewportError::FrameUnavailable),
        "unexpected error: {error}"
    );
}
