#[path = "ui_pixels/mod.rs"]
mod ui_pixels;

use acacia_ui_paint::{UiFilterOp, UiLayerEffect};
use ui_pixels::{assert_pixel, render, scene};

#[test]
fn production_ui_stencil_intersects_shapes_without_polygon_or_depth_caps() {
    use acacia_ui_paint::clip::{ClipId, ClipShape};
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let circle = ClipShape::Ellipse {
        center: [28.0; 2],
        radii: [12.0; 2],
    };
    let polygon = ClipShape::Polygon {
        points: (0..64)
            .map(|i| {
                let angle = i as f32 * std::f32::consts::TAU / 64.0;
                [28.0 + 12.0 * angle.cos(), 28.0 + 12.0 * angle.sin()]
            })
            .collect(),
        even_odd: true,
    };
    for shape in [circle, polygon] {
        for effects in [Vec::new(), vec![UiLayerEffect::None]] {
            let mut list = scene(&effects);
            list.batches[0].clip = list.clips.push_shape(ClipId::ROOT, shape.clone());
            let mut sibling = list.batches[0].clone();
            sibling.clip = ClipId::ROOT;
            sibling.instance_start = 1;
            list.batches.push(sibling);
            list.rect_instances
                .push(acacia_ui_paint::UiRectInstance::solid(
                    [44.0, 16.0],
                    [12.0, 12.0],
                    [0.0, 1.0, 0.0, 1.0],
                ));
            let pixels = render(&gpu, list, acacia_gpu::TextureFormat::Rgba8Unorm);
            assert_pixel(&pixels, [17, 17], [0, 0, 0, 255], 1);
            assert_pixel(&pixels, [28, 28], [255, 0, 0, 255], 1);
            assert_pixel(&pixels, [48, 20], [0, 255, 0, 255], 1);
        }
    }
    let mut list = scene(&[]);
    let mut clip = list.clips.push_shape(
        ClipId::ROOT,
        ClipShape::Ellipse {
            center: [28.0; 2],
            radii: [7.0; 2],
        },
    );
    for _ in 0..300 {
        clip = list.clips.push_shape(
            clip,
            ClipShape::Ellipse {
                center: [28.0; 2],
                radii: [12.0; 2],
            },
        );
    }
    list.batches[0].clip = clip;
    let pixels = render(&gpu, list, acacia_gpu::TextureFormat::Rgba8Unorm);
    assert_pixel(&pixels, [22, 22], [0, 0, 0, 255], 1);
    assert_pixel(&pixels, [28, 28], [255, 0, 0, 255], 1);
}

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
