use acacia_gpu::TextureFormat;
use acacia_render::ScreenSize;
use acacia_ui_paint::{
    ClipId, ClipShape, UiDrawEntryId, UiFilterOp, UiLayerEffect, UiLayerId, UiOverlayDrawList,
};

use super::{CanvasMode, SIZE, configured_world, render_prepared, scene};

const FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;
const TARGETS: [[u32; 2]; 3] = [[128, 96], [64, 48], [160, 112]];

fn point(mode: CanvasMode, [width, height]: [u32; 2], logical: [f32; 2]) -> [u32; 2] {
    let [x, y, w, h] = match mode {
        CanvasMode::Camera {
            screen_rect: Some(rect),
        } => rect.map(|value| value as f32),
        _ => [0.0, 0.0, width as f32, height as f32],
    };
    [
        (x + logical[0] * w / SIZE as f32) as u32,
        (y + logical[1] * h / SIZE as f32) as u32,
    ]
}

fn expect_pixel(pixels: &[u8], width: u32, [x, y]: [u32; 2], expected: [u8; 4]) {
    let start = ((y * width + x) * 4) as usize;
    let actual = &pixels[start..start + 4];
    assert!(
        actual
            .iter()
            .zip(expected)
            .all(|(value, expected)| value.abs_diff(expected) <= 2),
        "pixel [{x}, {y}]: expected {expected:?}, got {actual:?}"
    );
}

#[test]
fn resized_attachments_bound_overlay_and_camera_clips_when_window_metrics_lag() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for mode in [
        CanvasMode::Overlay,
        CanvasMode::Camera { screen_rect: None },
        CanvasMode::Camera {
            screen_rect: Some([8, 4, 48, 48]),
        },
    ] {
        for isolated in [false, true] {
            let mut effects = Vec::new();
            // Production camera canvases own a surface; effects are nested
            // inside it rather than composited straight onto scene depth.
            if matches!(mode, CanvasMode::Camera { .. }) {
                effects.push(UiLayerEffect::None);
            }
            if isolated {
                effects.push(UiLayerEffect::Filter(vec![UiFilterOp::Opacity(0.5)]));
            }
            let mut list = scene(&effects);
            let clip = list.clips.push_rect(ClipId::ROOT, [20.0, 20.0, 16.0, 16.0]);
            list.batches[0].clip = clip;
            if isolated {
                let layer = list.layers.resolve_order().next().unwrap();
                list.layers.set_boundary_clip(layer, clip);
            }
            let (mut world, feature) = configured_world(&gpu, list, FORMAT, mode, |_| {});
            let mut previous = TARGETS[0];
            for target in TARGETS {
                eprintln!(
                    "UI resize: {mode:?}, isolated={isolated}, metrics={previous:?}, attachment={target:?}"
                );
                world.insert_resource(ScreenSize {
                    width: previous[0],
                    height: previous[1],
                });
                acacia_ui_paint::ui_gpu_upload_system(&mut world);
                let pixels = render_prepared(&gpu, &world, feature.as_ref(), FORMAT, mode, target);
                let red = if isolated { 128 } else { 255 };
                // Both geometry and scissors must follow the new attachment,
                // even while this world's window metrics describe the last one.
                for logical in [[24.0, 28.0], [34.0, 28.0]] {
                    expect_pixel(
                        &pixels,
                        target[0],
                        point(mode, target, logical),
                        [red, 0, 0, 255],
                    );
                }
                for logical in [[18.0, 28.0], [38.0, 28.0]] {
                    expect_pixel(
                        &pixels,
                        target[0],
                        point(mode, target, logical),
                        [0, 0, 0, 255],
                    );
                }
                previous = target;
            }
        }
    }
}

#[test]
fn resized_backdrop_capture_uses_its_source_attachment_extent() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut list = scene(&[]);
    let layer = list.layers.open(UiLayerId::ROOT, 1, 6.0);
    list.layers.set_effect(
        layer,
        UiLayerEffect::Backdrop {
            filters: vec![UiFilterOp::Brightness(0.5)],
            opacity: 1.0,
        },
    );
    let clip = list
        .clips
        .push_shape(ClipId::ROOT, ClipShape::Rect([20.0, 20.0, 16.0, 16.0]));
    list.layers.set_boundary_clip(layer, clip);
    list.layers.grow(layer, [20.0, 20.0, 16.0, 16.0]);
    list.layers.close(layer, 1);
    list.layers.set_canvas(
        layer,
        UiDrawEntryId {
            entity: acacia_core::Entity::new(1, 1),
            view_index: 1,
        },
    );
    let (mut world, feature) = configured_world(&gpu, list, FORMAT, CanvasMode::Overlay, |world| {
        let entries = world.resource_mut::<UiOverlayDrawList>();
        entries.entries[0].screen_rect = Some([8, 4, 48, 48]);
        let mut next = entries.entries[0].clone();
        next.entity = acacia_core::Entity::new(1, 1);
        next.view_index = 1;
        next.batch_start = 1;
        next.batch_count = 0;
        entries.entries.push(next);
    });
    let mut previous = TARGETS[0];
    for target in TARGETS {
        world.insert_resource(ScreenSize {
            width: previous[0],
            height: previous[1],
        });
        acacia_ui_paint::ui_gpu_upload_system(&mut world);
        let pixels = render_prepared(
            &gpu,
            &world,
            feature.as_ref(),
            FORMAT,
            CanvasMode::Overlay,
            target,
        );
        // The later empty canvas reads the red already drawn by the first
        // canvas. Its screen rectangle stays fixed while the target resizes.
        expect_pixel(&pixels, target[0], [29, 25], [128, 0, 0, 255]);
        expect_pixel(&pixels, target[0], [21, 25], [255, 0, 0, 255]);
        expect_pixel(&pixels, target[0], [12, 25], [0, 0, 0, 255]);
        previous = target;
    }
}
