#[cfg(test)]
use std::time::Duration;

use acacia_editor::viewport::ViewportSurfaceKind;

use super::*;

#[test]
fn gpu_target_rendering_does_not_start_cpu_readback() {
    let Some(gpu) = crate::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(32, 16, gpu);
    let first = renderer.target.clone();
    renderer
        .render_to_target(ViewportSurfaceKind::RuntimeGameView, first.clone())
        .unwrap();
    assert_eq!((first.width, first.height), (32, 16));
    assert!(!renderer.has_pending_readback());
    assert_eq!(renderer.completed_readbacks, 0);

    renderer.resize(64, 32);
    let resized = renderer.target.clone();
    renderer
        .render_to_target(ViewportSurfaceKind::RuntimeGameView, resized.clone())
        .unwrap();
    assert_eq!((resized.width, resized.height), (64, 32));
    assert_ne!(resized.texture, first.texture);
    assert!(!renderer.has_pending_readback());
    assert_eq!(renderer.completed_readbacks, 0);

    let pixels = renderer
        .capture_frame(
            ViewportSurfaceKind::RuntimeGameView,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    assert_eq!(pixels.len(), 64 * 32 * 4);
    assert_eq!(renderer.completed_readbacks, 1);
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
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap_err();
    assert!(error.contains("engine failure"));
    renderer.poisoned = false;
    for state in [ViewportGpuState::Unavailable, ViewportGpuState::Lost] {
        renderer.gpu_state = state;
        let error = renderer
            .capture_frame(
                ViewportSurfaceKind::EditorWorld,
                acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
            )
            .unwrap_err();
        assert!(error.contains("GPU device"));
        assert_eq!(renderer.completed_readbacks, 0);
    }
}

#[cfg(feature = "rendering2d-test-support")]
pub fn counter_atlas(renderer: &mut ViewportRenderer) -> Handle<acacia_render2d::TextureAtlas> {
    use acacia_gpu::{
        Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureStore, TextureUsages,
    };
    let gpu = renderer
        .app
        .world
        .get_resource::<acacia_gpu::GpuDevice>()
        .unwrap()
        .clone();
    let texture = renderer.app.world.resource_mut::<TextureStore>().create(
        &gpu,
        &TextureDescriptor {
            label: "profiler counter atlas",
            size: Extent3d {
                width: 256,
                height: 256,
                depth_or_array_layers: 1,
            },
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );
    let atlas = Handle::new(AssetId::new());
    atlas.set_loading();
    atlas.set_loaded(acacia_render2d::TextureAtlas {
        width: 256,
        height: 256,
        gpu_texture: Some(texture),
        ..Default::default()
    });
    atlas
}

#[cfg(feature = "rendering2d-test-support")]
pub fn counter_sprite(renderer: &mut ViewportRenderer) -> acacia_render2d::SpriteRenderer {
    let sprite = Handle::new(AssetId::new());
    sprite.set_loading();
    sprite.set_loaded(acacia_render2d::Sprite::from_atlas(
        counter_atlas(renderer),
        acacia_render2d::Rect2::new(Vec2::ZERO, Vec2::splat(64.0)),
        Vec2::splat(0.5),
        100.0,
    ));
    acacia_render2d::SpriteRenderer::new(sprite)
}

#[cfg(test)]
mod render_errors;

pub mod camera_effects;
pub mod convergence;
