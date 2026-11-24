// A drop shadow is the layer's coverage, moved and tinted, beneath the layer.
// The scene's one rect is red over (16, 16) to (40, 40), on black.

use super::{assert_pixel, pixel, render, scene};
use acacia_ui_paint::UiEffect;

const HALF_BLUE: [f32; 4] = [0.0, 0.0, 1.0, 0.5];

fn shadowed(gpu: &acacia_gpu::GpuDevice, offset: [f32; 2], deviation: f32) -> Vec<u8> {
    render(
        gpu,
        scene(&[vec![UiEffect::DropShadow {
            offset,
            deviation,
            color: HALF_BLUE,
        }]]),
        acacia_gpu::TextureFormat::Rgba8Unorm,
    )
}

#[test]
fn a_sharp_drop_shadow_is_the_layer_moved_and_tinted_beneath_it() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let pixels = shadowed(&gpu, [4.0, 4.0], 0.0);
    assert_pixel(&pixels, [18, 18], [255, 0, 0, 255], 1);
    // The layer lands over its own shadow.
    assert_pixel(&pixels, [30, 30], [255, 0, 0, 255], 1);
    // The shadow lies where the layer is not, as far off as the offset says
    // and no further, in its half-covering blue.
    assert_pixel(&pixels, [42, 42], [0, 0, 128, 255], 2);
    assert_pixel(&pixels, [43, 21], [0, 0, 128, 255], 2);
    assert_pixel(&pixels, [21, 43], [0, 0, 128, 255], 2);
    assert_pixel(&pixels, [44, 44], [0, 0, 0, 255], 1);
    assert_pixel(&pixels, [42, 19], [0, 0, 0, 255], 1);
    assert_pixel(&pixels, [19, 42], [0, 0, 0, 255], 1);
}

#[test]
fn a_blurred_drop_shadow_fades_across_the_edge_a_sharp_one_cuts() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let sharp = shadowed(&gpu, [2.0, 2.0], 0.0);
    let blurred = shadowed(&gpu, [2.0, 2.0], 1.0);
    // The sharp shadow ends at x = 42; the blurred one fades either side of
    // it, darker inside the edge than past it.
    assert_pixel(&sharp, [42, 30], [0, 0, 0, 255], 1);
    let inside = pixel(&blurred, [40, 30])[2];
    let past = pixel(&blurred, [42, 30])[2];
    assert!(
        0 < past && past < inside && inside < 128,
        "the shadow fades across its edge: {inside} inside, {past} past"
    );
    // The layer is not blurred with its shadow, and still lands on top.
    assert_pixel(&blurred, [39, 30], [255, 0, 0, 255], 1);
    assert_pixel(&blurred, [16, 30], [255, 0, 0, 255], 1);
}
