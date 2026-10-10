#[allow(clippy::module_inception)]
#[path = "ui_pixels/mod.rs"]
mod ui_pixels;

use acacia_ui_paint::{UiFilterOp, UiLayerEffect};
use ui_pixels::{assert_pixel, render, scene};

#[test]
fn production_elliptical_corners_match_hit_testing_on_every_canvas() {
    use acacia_ui_paint::clip::{ClipId, ClipShape};
    use ui_pixels::{render_in, CanvasMode};
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shape = ClipShape::rounded_rect(
        [16.0, 16.0, 24.0, 24.0],
        [[20.0, 4.0], [4.0, 16.0], [12.0, 6.0], [3.0, 12.0]],
    );
    for mode in [
        CanvasMode::Overlay,
        CanvasMode::Camera { screen_rect: None },
        CanvasMode::World {
            projection: glam::Mat4::IDENTITY,
            depth_test: true,
            depth_attachment: true,
        },
    ] {
        for isolated in [false, true] {
            let mut effects = Vec::new();
            // Match ui_paint_system: camera and world canvases always own a surface.
            if !matches!(mode, CanvasMode::Overlay) {
                effects.push(UiLayerEffect::None);
            }
            if isolated {
                effects.push(UiLayerEffect::None);
            }
            let mut list = scene(&effects);
            let clip = list.clips.push_shape(ClipId::ROOT, shape.clone());
            list.batches[0].clip = clip;
            if isolated {
                let layer = list.layers.resolve_order().next().unwrap();
                list.layers.set_boundary_clip(layer, clip);
            }
            let pixels = render_in(&gpu, list, acacia_gpu::TextureFormat::Rgba8Unorm, mode);
            for y in 17..39 {
                for x in 17..39 {
                    let red = if shape.contains([x as f32 + 0.5, y as f32 + 0.5]) {
                        255
                    } else {
                        0
                    };
                    assert_pixel(&pixels, [x, y], [red, 0, 0, 255], 1);
                }
            }
        }
    }
}

#[test]
fn production_ui_effects_and_clips_match_on_camera_and_world_canvases() {
    use acacia_ui_paint::clip::{ClipId, ClipShape};
    use ui_pixels::{render_in, CanvasMode};
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for mode in [
        CanvasMode::Overlay,
        CanvasMode::Camera { screen_rect: None },
        CanvasMode::World {
            projection: glam::Mat4::IDENTITY,
            depth_test: true,
            depth_attachment: true,
        },
    ] {
        let mut list = scene(&[
            UiLayerEffect::None,
            UiLayerEffect::Filter(vec![UiFilterOp::Opacity(0.5)]),
        ]);
        list.batches[0].clip = list.clips.push_shape(
            ClipId::ROOT,
            ClipShape::Ellipse {
                center: [28.0; 2],
                radii: [12.0; 2],
            },
        );
        let pixels = render_in(&gpu, list, acacia_gpu::TextureFormat::Rgba8Unorm, mode);
        assert_pixel(&pixels, [17, 17], [0, 0, 0, 255], 1);
        assert_pixel(&pixels, [28, 28], [128, 0, 0, 255], 2);
        assert_pixel(&pixels, [4, 4], [0, 0, 0, 255], 1);
    }
}

#[test]
fn production_ui_layers_follow_viewports_and_world_projection_with_scene_depth() {
    use ui_pixels::{render_in, CanvasMode};
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let format = acacia_gpu::TextureFormat::Rgba8Unorm;
    let effects = [
        UiLayerEffect::None,
        UiLayerEffect::Filter(vec![UiFilterOp::Opacity(0.5)]),
    ];
    let camera = render_in(
        &gpu,
        scene(&effects),
        format,
        CanvasMode::Camera {
            screen_rect: Some([24, 24, 32, 32]),
        },
    );
    assert_pixel(&camera, [36, 36], [128, 0, 0, 255], 2);
    assert_pixel(&camera, [24, 24], [0, 0, 0, 255], 1);
    for (z, depth_test, expected) in [(0.1, true, 128), (0.5, true, 0), (0.5, false, 128)] {
        let projection = glam::Mat4::from_scale_rotation_translation(
            glam::Vec3::new(0.5, 0.5, 1.0),
            glam::Quat::IDENTITY,
            glam::Vec3::new(0.25, -0.25, z),
        );
        let pixels = render_in(
            &gpu,
            scene(&effects),
            format,
            CanvasMode::World {
                projection,
                depth_test,
                depth_attachment: true,
            },
        );
        assert_pixel(&pixels, [36, 36], [expected, 0, 0, 255], 2);
        assert_pixel(&pixels, [24, 24], [0, 0, 0, 255], 1);
    }
}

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
            .as_chunks::<4>()
            .0
            .iter()
            .zip(isolated.as_chunks::<4>().0)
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

#[test]
fn production_ui_filters_clamp_each_operation_and_preserve_blur_order() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let format = acacia_gpu::TextureFormat::Rgba8Unorm;
    let pixels = render(
        &gpu,
        scene(&[UiLayerEffect::Filter(vec![
            UiFilterOp::Brightness(2.0),
            UiFilterOp::Brightness(0.5),
        ])]),
        format,
    );
    assert_pixel(&pixels, [28, 28], [128, 0, 0, 255], 2);
    let mut values = Vec::new();
    for ops in [
        vec![UiFilterOp::Brightness(2.0), UiFilterOp::Blur(2.0)],
        vec![UiFilterOp::Blur(2.0), UiFilterOp::Brightness(2.0)],
    ] {
        let mut list = scene(&[UiLayerEffect::Filter(ops)]);
        list.rect_instances[0] = acacia_ui_paint::UiRectInstance::solid(
            [16.0, 16.0],
            [12.0, 24.0],
            [1.0, 0.0, 0.0, 1.0],
        );
        list.rect_instances
            .push(acacia_ui_paint::UiRectInstance::solid(
                [28.0, 16.0],
                [12.0, 24.0],
                [0.0, 0.0, 1.0, 1.0],
            ));
        list.batches[0].instance_count = 2;
        values.push(ui_pixels::pixel(&render(&gpu, list, format), [27, 28]));
    }
    assert!(values[1][0] > values[0][0] + 50, "{values:?}");
    assert!(values[1][2] > values[0][2] + 40, "{values:?}");
}

#[test]
fn production_ui_blur_samples_before_ancestor_clipping_and_composites_inside_it() {
    use acacia_ui_paint::clip::{ClipId, ClipShape};
    use ui_pixels::{render_in, CanvasMode};
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for mode in [
        CanvasMode::Overlay,
        CanvasMode::Camera { screen_rect: None },
        CanvasMode::World {
            projection: glam::Mat4::IDENTITY,
            depth_test: true,
            depth_attachment: true,
        },
    ] {
        for shape in [
            ClipShape::Rect([20.0, 20.0, 16.0, 16.0]),
            ClipShape::Ellipse {
                center: [28.0; 2],
                radii: [8.0; 2],
            },
        ] {
            let mut list = scene(&[
                UiLayerEffect::None,
                UiLayerEffect::Filter(vec![UiFilterOp::Blur(2.0)]),
            ]);
            let clip = list.clips.push_shape(ClipId::ROOT, shape.clone());
            let layer = list.layers.resolve_order().next().unwrap();
            list.layers.set_boundary_clip(layer, clip);
            list.batches[0].clip = clip;
            let pixels = render_in(&gpu, list, acacia_gpu::TextureFormat::Rgba8Unorm, mode);
            assert_pixel(&pixels, [19, 28], [0, 0, 0, 255], 1);
            assert_pixel(&pixels, [21, 28], [255, 0, 0, 255], 4);
            if matches!(shape, ClipShape::Ellipse { .. }) {
                assert_pixel(&pixels, [21, 21], [0, 0, 0, 255], 1);
            }
        }
    }
}

#[test]
fn production_ui_oversized_bounds_keep_effects_and_shaped_clips() {
    use acacia_ui_paint::clip::{ClipId, ClipShape};
    use ui_pixels::{render_in, CanvasMode};
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for mode in [
        CanvasMode::Overlay,
        CanvasMode::Camera { screen_rect: None },
        CanvasMode::World {
            projection: glam::Mat4::IDENTITY,
            depth_test: true,
            depth_attachment: true,
        },
    ] {
        let mut list = scene(&[
            UiLayerEffect::None,
            UiLayerEffect::Filter(vec![UiFilterOp::Opacity(0.5)]),
        ]);
        let layers: Vec<_> = list.layers.resolve_order().collect();
        for layer in layers.iter().copied() {
            list.layers.grow(layer, [0.0, 0.0, 3.0e38, 3.0e38]);
        }
        let clip = list.clips.push_shape(
            ClipId::ROOT,
            ClipShape::Ellipse {
                center: [28.0; 2],
                radii: [12.0; 2],
            },
        );
        list.layers.set_boundary_clip(layers[0], clip);
        list.batches[0].clip = clip;
        let pixels = render_in(&gpu, list, acacia_gpu::TextureFormat::Rgba8Unorm, mode);
        assert_pixel(&pixels, [28, 28], [128, 0, 0, 255], 2);
        assert_pixel(&pixels, [17, 17], [0, 0, 0, 255], 1);
    }
}
