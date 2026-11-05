use acacia_gpu::TextureFormat;
use acacia_ui_paint::{UiFilterOp, UiLayerEffect, UiOverlayDrawList};

use super::{CanvasMode, SIZE, assert_pixel, configured_world, render_prepared, scene};

#[test]
fn remounted_canvas_restores_a_view_slot_used_by_an_effect_layer() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for effect in [
        UiLayerEffect::None,
        UiLayerEffect::Filter(vec![UiFilterOp::Opacity(0.5)]),
        UiLayerEffect::Filter(vec![UiFilterOp::Blur(2.0)]),
    ] {
        let format = TextureFormat::Rgba8Unorm;
        let (mut world, feature) =
            configured_world(&gpu, scene(&[]), format, CanvasMode::Overlay, |world| {
                let entries = &mut world.resource_mut::<UiOverlayDrawList>().entries;
                let mut window = entries[0].clone();
                window.entity = acacia_core::Entity::new(1, 1);
                window.view_index = 1;
                entries[0].batch_count = 0;
                entries.push(window);
            });
        let entries = world.resource::<UiOverlayDrawList>().entries.clone();
        for generation in 1..=3 {
            let pixels = render_prepared(
                &gpu,
                &world,
                feature.as_ref(),
                format,
                CanvasMode::Overlay,
                [SIZE; 2],
            );
            assert_pixel(&pixels, [18, 18], [255, 0, 0, 255], 1);
            assert_pixel(&pixels, [38, 38], [255, 0, 0, 255], 1);
            assert_pixel(&pixels, [4, 4], [0, 0, 0, 255], 1);

            // Removing the window makes its view slot available to a layer.
            let mut desktop = entries[0].clone();
            desktop.batch_count = 1;
            world.insert_resource(UiOverlayDrawList {
                entries: vec![desktop],
            });
            world.insert_resource(scene(std::slice::from_ref(&effect)));
            acacia_ui_paint::ui_gpu_upload_system(&mut world);
            render_prepared(
                &gpu,
                &world,
                feature.as_ref(),
                format,
                CanvasMode::Overlay,
                [SIZE; 2],
            );

            // The remounted window asks for the same projection as before,
            // but its GPU slot now contains the layer's cropped projection.
            let mut remounted = entries.clone();
            remounted[1].entity = acacia_core::Entity::new(1, generation + 1);
            world.insert_resource(UiOverlayDrawList { entries: remounted });
            world.insert_resource(scene(&[]));
            acacia_ui_paint::ui_gpu_upload_system(&mut world);
        }
        let pixels = render_prepared(
            &gpu,
            &world,
            feature.as_ref(),
            format,
            CanvasMode::Overlay,
            [SIZE; 2],
        );
        assert_pixel(&pixels, [18, 18], [255, 0, 0, 255], 1);
        assert_pixel(&pixels, [38, 38], [255, 0, 0, 255], 1);
        assert_pixel(&pixels, [4, 4], [0, 0, 0, 255], 1);
    }
}
