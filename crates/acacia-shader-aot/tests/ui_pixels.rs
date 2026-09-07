#[path = "ui_pixels/mod.rs"]
mod ui_pixels;

use acacia_ui_paint::{UiFilterOp, UiLayerEffect};
use ui_pixels::{assert_pixel, render, scene};

#[test]
fn production_ui_shaders_draw_and_composite_nested_layers() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for format in [
        acacia_gpu::TextureFormat::Rgba8Unorm,
        acacia_gpu::TextureFormat::Rgba8UnormSrgb,
    ] {
        let plain = render(&gpu, scene(&[]), format);
        assert_pixel(&plain, [24, 24], [255, 0, 0, 255], 1);
        assert_pixel(&plain, [4, 4], [0, 0, 0, 255], 1);

        let isolated = render(&gpu, scene(&[UiLayerEffect::None]), format);
        for (index, (expected, actual)) in plain
            .chunks_exact(4)
            .zip(isolated.chunks_exact(4))
            .enumerate()
        {
            // An intermediate RGBA8 surface adds one quantization step at antialiased edges.
            assert!(
                expected
                    .iter()
                    .zip(actual)
                    .all(|(left, right)| left.abs_diff(*right) <= 1),
                "isolation changed pixel [{}, {}] for {format:?}",
                index % ui_pixels::SIZE as usize,
                index / ui_pixels::SIZE as usize
            );
        }

        let nested = render(
            &gpu,
            scene(&[
                UiLayerEffect::Filter(vec![UiFilterOp::Opacity(0.5)]),
                UiLayerEffect::None,
            ]),
            format,
        );
        let red = if format.is_srgb() { 188 } else { 128 };
        assert_pixel(&nested, [24, 24], [red, 0, 0, 255], 2);
        assert_pixel(&nested, [4, 4], [0, 0, 0, 255], 1);
    }
}

#[test]
fn production_ui_blur_spreads_coverage_without_filling_the_surface() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let pixels = render(
        &gpu,
        scene(&[UiLayerEffect::Filter(vec![UiFilterOp::Blur(2.0)])]),
        acacia_gpu::TextureFormat::Rgba8Unorm,
    );
    let outside = ui_pixels::pixel(&pixels, [14, 24]);
    assert!(outside[0] > 0 && outside[0] < 128, "{outside:?}");
    assert_pixel(&pixels, [24, 24], [255, 0, 0, 255], 2);
    assert_pixel(&pixels, [4, 4], [0, 0, 0, 255], 1);
}
