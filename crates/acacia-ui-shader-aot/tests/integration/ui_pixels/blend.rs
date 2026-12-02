// A blended layer laid onto what lies beneath it.
//
// An opaque backdrop rect covers (8, 16) to (32, 40) and the blended layer's
// opaque rect (24, 16) to (48, 40), on the opaque black the target is cleared
// to, so every mode is the one the compositing specification states with no
// partial coverage to approximate. The colours are written as the bytes the
// target stores, and every blend is computed over those.

use super::{CanvasMode, assert_pixel, render_in};
use acacia_ui_api::UiBlendMode;
use acacia_ui_paint::batch::{BatchKind, UiBatch};
use acacia_ui_paint::{ClipId, UiDrawList, UiEffect, UiLayerId, UiRectInstance};

const BACKDROP: [u8; 3] = [51, 153, 204];
const SOURCE: [u8; 3] = [178, 77, 102];

/// Each mode, with B(backdrop, source) where the two overlap and B(black,
/// source) where the layer covers only the cleared target.
const MODES: [(UiBlendMode, [u8; 3], [u8; 3]); 17] = [
    (UiBlendMode::Normal, [178, 77, 102], [178, 77, 102]),
    (UiBlendMode::Multiply, [36, 46, 82], [0, 0, 0]),
    (UiBlendMode::Screen, [193, 184, 224], [178, 77, 102]),
    (UiBlendMode::Overlay, [71, 113, 194], [0, 0, 0]),
    (UiBlendMode::Darken, [51, 77, 102], [0, 0, 0]),
    (UiBlendMode::Lighten, [178, 153, 204], [178, 77, 102]),
    (UiBlendMode::ColorDodge, [169, 219, 255], [0, 0, 0]),
    (UiBlendMode::ColorBurn, [0, 0, 128], [0, 0, 0]),
    (UiBlendMode::HardLight, [132, 92, 163], [101, 0, 0]),
    (UiBlendMode::SoftLight, [76, 129, 196], [0, 0, 0]),
    (UiBlendMode::Difference, [127, 76, 102], [178, 77, 102]),
    (UiBlendMode::Exclusion, [158, 138, 143], [178, 77, 102]),
    (UiBlendMode::Hue, [231, 78, 116], [0, 0, 0]),
    (UiBlendMode::Saturation, [77, 145, 178], [0, 0, 0]),
    (UiBlendMode::Color, [196, 95, 120], [0, 0, 0]),
    (UiBlendMode::Luminosity, [33, 135, 186], [110, 110, 110]),
    (UiBlendMode::PlusLighter, [229, 230, 255], [178, 77, 102]),
];

fn rect(list: &mut UiDrawList, position: [f32; 2], [r, g, b]: [u8; 3]) {
    let color = [r, g, b, 255].map(|byte| f32::from(byte) / 255.0);
    list.batches.push(UiBatch {
        kind: BatchKind::Rect,
        instance_start: list.rect_instances.len() as u32,
        instance_count: 1,
        clip: ClipId::ROOT,
        image_source: None,
        image_sampler: Default::default(),
        transform: None,
        view_slot: 0,
    });
    list.rect_instances
        .push(UiRectInstance::solid(position, [24.0, 24.0], color));
}

/// The backdrop, then the layer blended onto it; inside a layer of their own
/// when `isolated`, so the blend lands in a parent's surface.
fn blended(mode: UiBlendMode, isolated: bool) -> UiDrawList {
    let mut list = UiDrawList::new();
    let parent = if isolated {
        list.layers.open(UiLayerId::ROOT, 0, 0.0)
    } else {
        UiLayerId::ROOT
    };
    rect(&mut list, [8.0, 16.0], BACKDROP);
    list.layers.grow(parent, [8.0, 16.0, 24.0, 24.0]);
    let layer = list.layers.open(parent, 1, 6.0);
    list.layers.set_chain(layer, vec![UiEffect::Blend(mode)]);
    rect(&mut list, [24.0, 16.0], SOURCE);
    list.layers.grow(layer, [24.0, 16.0, 24.0, 24.0]);
    list.layers.close(layer, 2);
    if isolated {
        list.layers.close(parent, 2);
    }
    list
}

fn opaque([r, g, b]: [u8; 3]) -> [u8; 4] {
    [r, g, b, 255]
}

#[test]
fn every_blend_mode_lays_the_layer_onto_its_backdrop_as_css_states() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (mode, overlap, alone) in MODES {
        let pixels = render_in(
            &gpu,
            blended(mode, false),
            acacia_rhi::TextureFormat::Rgba8Unorm,
            CanvasMode::Overlay,
        );
        let at = |point, expected| {
            let actual = super::pixel(&pixels, point);
            assert!(
                actual
                    .iter()
                    .zip(opaque(expected))
                    .all(|(value, expected)| value.abs_diff(expected) <= 2),
                "{mode:?} at {point:?}: expected {expected:?}, got {actual:?}"
            );
        };
        at([28, 28], overlap);
        at([40, 28], alone);
        // Where the layer's surface reaches but nothing in it drew, the
        // backdrop is left as it was, whatever the mode.
        at([20, 28], BACKDROP);
        at([12, 28], BACKDROP);
    }
}

/// A blend lands the same way whatever it lands in: the target of a canvas
/// drawn as an overlay, over a camera or in the world, or another layer's
/// surface. Multiply is the GPU's blend state, darken is that and the shader
/// laying the layer over white, and overlay reads a copy of the backdrop.
#[test]
fn a_blend_lands_alike_in_every_target_it_composites_into() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (mode, overlap, _) in [MODES[1], MODES[3], MODES[4]] {
        for (canvas, isolated) in [
            (CanvasMode::Overlay, true),
            (CanvasMode::Camera { screen_rect: None }, false),
            (
                CanvasMode::World {
                    projection: glam::Mat4::IDENTITY,
                    depth_test: true,
                    depth_attachment: true,
                },
                false,
            ),
        ] {
            let pixels = render_in(
                &gpu,
                blended(mode, isolated),
                acacia_rhi::TextureFormat::Rgba8Unorm,
                canvas,
            );
            assert_pixel(&pixels, [28, 28], opaque(overlap), 2);
            assert_pixel(&pixels, [20, 28], opaque(BACKDROP), 2);
        }
    }
}

#[test]
fn css_srgb_filters_and_backdrop_blends_match_on_srgb_targets() {
    use acacia_ui_paint::UiColorMatrix;

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (mode, overlap, _) in [MODES[3], MODES[9], MODES[10], MODES[14]] {
        let pixels = render_in(
            &gpu,
            blended(mode, false),
            acacia_rhi::TextureFormat::Rgba8UnormSrgb,
            CanvasMode::Overlay,
        );
        assert_pixel(&pixels, [28, 28], opaque(overlap), 2);
        assert_pixel(&pixels, [20, 28], opaque(BACKDROP), 2);
    }

    for format in [
        acacia_rhi::TextureFormat::Rgba8Unorm,
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
    ] {
        let mut list = UiDrawList::new();
        rect(&mut list, [8.0, 16.0], [200, 100, 50]);
        let layer = list.layers.open(UiLayerId::ROOT, 0, 0.0);
        list.layers.set_chain(
            layer,
            vec![
                UiEffect::ColorMatrix(UiColorMatrix::invert(1.0)),
                UiEffect::ColorMatrix(UiColorMatrix::sepia(1.0)),
                UiEffect::ColorMatrix(UiColorMatrix::hue_rotate((90.0_f32).to_radians())),
            ],
        );
        list.layers.grow(layer, [8.0, 16.0, 24.0, 24.0]);
        list.layers.close(layer, 1);

        let out = super::pixel(&render_in(&gpu, list, format, CanvasMode::Overlay), [16, 24]);
        let mut expected = [200.0 / 255.0, 100.0 / 255.0, 50.0 / 255.0];
        for matrix in [
            UiColorMatrix::invert(1.0).color,
            UiColorMatrix::sepia(1.0).color,
            UiColorMatrix::hue_rotate((90.0_f32).to_radians()).color,
        ] {
            expected = [
                (matrix[0][0] * expected[0] + matrix[0][1] * expected[1] + matrix[0][2] * expected[2] + matrix[0][3])
                    .clamp(0.0, 1.0),
                (matrix[1][0] * expected[0] + matrix[1][1] * expected[1] + matrix[1][2] * expected[2] + matrix[1][3])
                    .clamp(0.0, 1.0),
                (matrix[2][0] * expected[0] + matrix[2][1] * expected[1] + matrix[2][2] * expected[2] + matrix[2][3])
                    .clamp(0.0, 1.0),
            ];
        }
        let expected_u8 = [
            (expected[0] * 255.0).round() as u8,
            (expected[1] * 255.0).round() as u8,
            (expected[2] * 255.0).round() as u8,
            255,
        ];
        assert!(
            out.iter()
                .zip(expected_u8)
                .all(|(actual, want)| actual.abs_diff(want) <= 3),
            "{format:?}: expected {expected_u8:?}, got {out:?}"
        );
    }
}
