use acacia_ui_paint::batch::{UiOverlayDrawList, UiScreenCameraDrawList};
use acacia_ui_paint::clip::{ClipId, ClipShape};
use acacia_ui_paint::{UiFilterOp, UiLayerEffect};

use super::{assert_pixel, render_configured, scene, CanvasMode, SIZE};

#[test]
fn production_canvas_scaling_keeps_clips_aligned_with_direct_and_isolated_geometry() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let layout_size = [SIZE as f32 / 1.5; 2];
    for mode in [
        CanvasMode::Overlay,
        CanvasMode::Camera { screen_rect: None },
    ] {
        for isolated in [false, true] {
            for shaped in [false, true] {
                eprintln!("canvas clip case: {mode:?}, isolated={isolated}, shaped={shaped}");
                let mut effects = Vec::new();
                // Camera canvases own a surface in the production paint path.
                if matches!(mode, CanvasMode::Camera { .. }) {
                    effects.push(UiLayerEffect::None);
                }
                if isolated {
                    effects.push(UiLayerEffect::Filter(vec![UiFilterOp::Opacity(0.5)]));
                }
                let mut list = scene(&effects);
                let viewport = list.clips.push_shape(
                    ClipId::ROOT,
                    ClipShape::Rect([0.0, 0.0, layout_size[0], layout_size[1]]),
                );
                let shape = if shaped {
                    ClipShape::Ellipse {
                        center: [28.0; 2],
                        radii: [8.0; 2],
                    }
                } else {
                    ClipShape::Rect([20.0, 20.0, 16.0, 16.0])
                };
                let clip = list.clips.push_shape(viewport, shape);
                list.batches[0].clip = clip;
                if isolated {
                    let layer = list.layers.resolve_order().next().unwrap();
                    list.layers.set_boundary_clip(layer, clip);
                }
                let pixels = render_configured(
                    &gpu,
                    list,
                    acacia_gpu::TextureFormat::Rgba8Unorm,
                    mode,
                    |world| {
                        if let Some(entries) = world.get_resource_mut::<UiOverlayDrawList>() {
                            entries.entries[0].layout_size = layout_size;
                        }
                        if let Some(entries) = world.get_resource_mut::<UiScreenCameraDrawList>() {
                            entries.entries[0].layout_size = layout_size;
                        }
                    },
                );
                let red = if isolated { 128 } else { 255 };
                // Logical clip [20,36] becomes target [30,54]. Both axes must
                // retain coverage beyond the unscaled clip and canvas extents.
                assert_pixel(&pixels, [51, 42], [red, 0, 0, 255], 2);
                assert_pixel(&pixels, [42, 51], [red, 0, 0, 255], 2);
                assert_pixel(&pixels, [58, 42], [0, 0, 0, 255], 1);
                assert_pixel(&pixels, [42, 58], [0, 0, 0, 255], 1);
                assert_pixel(&pixels, [27, 42], [0, 0, 0, 255], 1);
                assert_pixel(
                    &pixels,
                    [31, 31],
                    [if shaped { 0 } else { red }, 0, 0, 255],
                    2,
                );
            }
        }
    }
}
