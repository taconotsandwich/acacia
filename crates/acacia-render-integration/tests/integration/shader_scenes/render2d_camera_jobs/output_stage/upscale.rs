//! The output stage follows `acacia-render2d`'s `sprites_upscale` pass: a 2D
//! camera's virtual resolution picture, scaled up, and the bars around it are
//! shown through the color vision filter and at the brightness alike.

use acacia_core::Vector2Int;
use acacia_render::CameraClearMode;
use acacia_render2d::{PixelFramingMode, PixelScalingMode};
use acacia_shader_test_support::SIZE;
use glam::Vec2;

use super::super::{TEAL, assert_pixels_in, camera, render, spawn_camera};
use super::{DEUTERANOPIA, WINDOW_FORMATS, pixel_at, set_brightness, shown, simulate_deuteranopia, stage_app};

/// A 16x8 picture letterboxed into the 64x64 window fills rows 16 to 48 at
/// 4x. Its camera at x 32 sees the white tile in its left half and its
/// background in its right half.
const PICTURE_TILE: (u32, u32) = (16, 32);
const PICTURE_BACKGROUND: (u32, u32) = (48, 32);
/// The bars above and below the picture, the top one over the tile's column.
const TOP_BAR: (u32, u32) = (16, 4);
const BOTTOM_BAR: (u32, u32) = (48, 60);

#[test]
fn a_virtual_resolution_picture_and_its_bars_are_shown_through_the_filter_at_the_brightness() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for format in WINDOW_FORMATS {
        let (mut app, output) = stage_app(&gpu, format, TEAL);
        spawn_camera(
            &mut app,
            camera(1, [0.0, 0.0, 1.0, 1.0], CameraClearMode::SolidColor, TEAL)
                .with_scaling_mode(PixelScalingMode::PixelPerfectViewport)
                .with_reference_resolution(Vector2Int::new(16, 8))
                .expect("valid reference resolution")
                .with_framing_mode(PixelFramingMode::Letterbox),
            Vec2::new(32.0, 0.0),
        );
        let pixels = render(&mut app, &gpu, output);
        let drawn =
            [PICTURE_TILE, PICTURE_BACKGROUND, TOP_BAR, BOTTOM_BAR].map(|(x, y)| (x, y, pixel_at(&pixels, SIZE, x, y)));
        assert_ne!(
            drawn[2].2, drawn[0].2,
            "{format:?}: the top bar is not the tile under it"
        );

        simulate_deuteranopia(&mut app.world);
        set_brightness(&mut app, 2.0);
        let pixels = render(&mut app, &gpu, output);
        let want = drawn.map(|(x, y, drawn)| (x, y, shown(drawn, Some(&DEUTERANOPIA), 2.0)));
        assert_ne!(want[2].2, drawn[2].2, "{format:?}");
        assert_pixels_in(&pixels, SIZE, &want);
    }
}
