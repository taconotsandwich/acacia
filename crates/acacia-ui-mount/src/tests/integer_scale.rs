use super::*;

#[test]
fn exact_multiples_preserve_reference_resolution_across_all_match_modes() {
    let reference = [320.0, 180.0];
    for factor in [1_u32, 2, 3, 4, 5, 6, 8, 12] {
        let width = (320 * factor) as f32;
        let height = (180 * factor) as f32;
        for mode in [
            CanvasScreenMatchMode::Expand,
            CanvasScreenMatchMode::Shrink,
            CanvasScreenMatchMode::MatchWidthOrHeight,
        ] {
            for weight in [0.0, 0.25, 0.5, 0.7, 1.0] {
                let resolved = resolve_integer_canvas_scale(width, height, 1.0, reference, mode, weight);
                assert_eq!(resolved.scale_factor(), factor, "mode={mode:?} weight={weight}");
                assert_eq!(resolved.physical_size, [width, height]);
                assert_eq!(resolved.layout_size, (320.0, 180.0));
            }
        }
    }
}

#[test]
fn non_multiple_viewports_keep_uniform_integer_pixel_grid_and_mode_invariants() {
    let reference = [320.0, 180.0];

    // 1366 x 768: sx = 4.26875, sy = 4.26666...
    let expand_laptop = resolve_integer_canvas_scale(1366.0, 768.0, 1.0, reference, CanvasScreenMatchMode::Expand, 0.5);
    assert_eq!(expand_laptop.scale_factor(), 4);
    assert_eq!(expand_laptop.layout_size, (341.5, 192.0));
    assert!(expand_laptop.layout_size.0 >= reference[0]);
    assert!(expand_laptop.layout_size.1 >= reference[1]);
    assert_eq!(expand_laptop.physical_size[0] / expand_laptop.layout_size.0, 4.0);
    assert_eq!(expand_laptop.physical_size[1] / expand_laptop.layout_size.1, 4.0);

    let shrink_laptop = resolve_integer_canvas_scale(1366.0, 768.0, 1.0, reference, CanvasScreenMatchMode::Shrink, 0.5);
    assert_eq!(shrink_laptop.scale_factor(), 5);
    assert_eq!(shrink_laptop.layout_size, (273.2, 153.6));
    assert!(shrink_laptop.layout_size.0 <= reference[0]);
    assert!(shrink_laptop.layout_size.1 <= reference[1]);
    assert_eq!(shrink_laptop.physical_size[0] / shrink_laptop.layout_size.0, 5.0);
    assert_eq!(shrink_laptop.physical_size[1] / shrink_laptop.layout_size.1, 5.0);

    // Ultrawide 2560 x 1080 (sx = 8, sy = 6):
    let expand_ultrawide =
        resolve_integer_canvas_scale(2560.0, 1080.0, 1.0, reference, CanvasScreenMatchMode::Expand, 0.5);
    assert_eq!(expand_ultrawide.scale_factor(), 6);
    assert!((expand_ultrawide.layout_size.0 - 2560.0 / 6.0).abs() < 1.0e-4);
    assert_eq!(expand_ultrawide.layout_size.1, 180.0);

    let shrink_ultrawide =
        resolve_integer_canvas_scale(2560.0, 1080.0, 1.0, reference, CanvasScreenMatchMode::Shrink, 0.5);
    assert_eq!(shrink_ultrawide.scale_factor(), 8);
    assert_eq!(shrink_ultrawide.layout_size, (320.0, 135.0));

    let match_width = resolve_integer_canvas_scale(
        2560.0,
        1080.0,
        1.0,
        reference,
        CanvasScreenMatchMode::MatchWidthOrHeight,
        0.0,
    );
    assert_eq!(match_width.scale_factor(), 8);
    assert_eq!(match_width.layout_size, (320.0, 135.0));

    let match_height = resolve_integer_canvas_scale(
        2560.0,
        1080.0,
        1.0,
        reference,
        CanvasScreenMatchMode::MatchWidthOrHeight,
        1.0,
    );
    assert_eq!(match_height.scale_factor(), 6);
    assert_eq!(match_height.layout_size.1, 180.0);
}

#[test]
fn step_thresholds_and_log_blend_weights_round_in_the_expected_direction() {
    let reference = [320.0, 180.0];

    // One physical pixel below 4x width (1279 x 720):
    assert_eq!(
        resolve_integer_canvas_scale(1279.0, 720.0, 1.0, reference, CanvasScreenMatchMode::Expand, 0.5).scale_factor(),
        3
    );
    assert_eq!(
        resolve_integer_canvas_scale(1279.0, 720.0, 1.0, reference, CanvasScreenMatchMode::Shrink, 0.5).scale_factor(),
        4
    );
    assert_eq!(
        resolve_integer_canvas_scale(
            1279.0,
            720.0,
            1.0,
            reference,
            CanvasScreenMatchMode::MatchWidthOrHeight,
            0.5
        )
        .scale_factor(),
        3
    );

    // One physical pixel above 4x width (1281 x 720):
    assert_eq!(
        resolve_integer_canvas_scale(1281.0, 720.0, 1.0, reference, CanvasScreenMatchMode::Expand, 0.5).scale_factor(),
        4
    );
    assert_eq!(
        resolve_integer_canvas_scale(1281.0, 720.0, 1.0, reference, CanvasScreenMatchMode::Shrink, 0.5).scale_factor(),
        5
    );

    // One f32 ULP above 320.0 on reference width makes sx strictly below 4.0:
    let slightly_wider_ref = [f32::from_bits(320.0_f32.to_bits() + 1), 180.0];
    assert_eq!(
        resolve_integer_canvas_scale(
            1280.0,
            720.0,
            1.0,
            slightly_wider_ref,
            CanvasScreenMatchMode::MatchWidthOrHeight,
            0.5,
        )
        .scale_factor(),
        3
    );

    // Exact rational geometric means and asymmetric weights do not drop a step:
    // sx = 4, sy = 9, m = 0.5 -> 4^0.5 * 9^0.5 = 2 * 3 = 6.
    assert_eq!(
        resolve_integer_canvas_scale(
            400.0,
            900.0,
            1.0,
            [100.0, 100.0],
            CanvasScreenMatchMode::MatchWidthOrHeight,
            0.5,
        )
        .scale_factor(),
        6
    );
    // sx = 16, sy = 81, m = 0.25 -> 16^0.75 * 81^0.25 = 8 * 3 = 24
    // (whereas swapped weights 16^0.25 * 81^0.75 = 2 * 27 = 54).
    assert_eq!(
        resolve_integer_canvas_scale(
            1600.0,
            8100.0,
            1.0,
            [100.0, 100.0],
            CanvasScreenMatchMode::MatchWidthOrHeight,
            0.25,
        )
        .scale_factor(),
        24
    );
    assert_eq!(
        resolve_integer_canvas_scale(
            1600.0,
            8100.0,
            1.0,
            [100.0, 100.0],
            CanvasScreenMatchMode::MatchWidthOrHeight,
            0.75,
        )
        .scale_factor(),
        54
    );
}

#[test]
fn fractional_hidpi_window_scales_quantize_against_physical_pixels() {
    // 1920 x 1080 physical monitor across standard and fractional OS DPI scales:
    for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0, 2.25, 3.0] {
        let logical_w = 1920.0 / scale;
        let logical_h = 1080.0 / scale;
        let resolved = resolve_integer_canvas_scale(
            logical_w,
            logical_h,
            scale,
            [320.0, 180.0],
            CanvasScreenMatchMode::MatchWidthOrHeight,
            0.5,
        );
        assert_eq!(resolved.scale_factor(), 6, "scale={scale}");
        assert_eq!(resolved.physical_size, [1920.0, 1080.0], "scale={scale}");
        assert_eq!(resolved.layout_size, (320.0, 180.0), "scale={scale}");
    }

    // 1920 x 1080 physical at 1.5x DPI (1280 x 720 logical) with [384, 216]
    // is an exact 5x physical fit (logical floor would give 3 * 1.5 = 4.5x).
    let five_x = resolve_integer_canvas_scale(
        1920.0 / 1.5,
        1080.0 / 1.5,
        1.5,
        [384.0, 216.0],
        CanvasScreenMatchMode::Expand,
        0.5,
    );
    assert_eq!(five_x.scale_factor(), 5);
    assert_eq!(five_x.physical_size, [1920.0, 1080.0]);
    assert_eq!(five_x.layout_size, (384.0, 216.0));
}

#[test]
fn targets_smaller_than_reference_clamp_to_one_to_one_physical_pixels() {
    for mode in [
        CanvasScreenMatchMode::Expand,
        CanvasScreenMatchMode::Shrink,
        CanvasScreenMatchMode::MatchWidthOrHeight,
    ] {
        let resolved = resolve_integer_canvas_scale(240.0, 135.0, 1.0, [320.0, 180.0], mode, 0.5);
        assert_eq!(resolved.scale_factor(), 1, "mode={mode:?}");
        assert_eq!(resolved.layout_size, (240.0, 135.0), "mode={mode:?}");
    }
}

#[test]
fn sliver_targets_cap_scale_at_smaller_physical_axis_to_keep_square_pixels() {
    let sliver = resolve_integer_canvas_scale(4.0, 800.0, 1.0, [100.0, 100.0], CanvasScreenMatchMode::Shrink, 1.0);
    assert_eq!(sliver.scale_factor(), 4);
    assert_eq!(sliver.layout_size, (1.0, 200.0));
    assert_eq!(sliver.physical_size[0] / sliver.layout_size.0, 4.0);
    assert_eq!(sliver.physical_size[1] / sliver.layout_size.1, 4.0);
}

#[test]
fn non_finite_and_out_of_range_inputs_sanitize_to_finite_positive_results() {
    // Non-finite match_width_or_height falls back to 0.5 (6 on 400x900 vs 100x100),
    // while negative clamps to 0.0 (4) and > 1.0 clamps to 1.0 (9).
    assert_eq!(
        resolve_integer_canvas_scale(
            400.0,
            900.0,
            1.0,
            [100.0, 100.0],
            CanvasScreenMatchMode::MatchWidthOrHeight,
            f32::NAN,
        )
        .scale_factor(),
        6
    );
    assert_eq!(
        resolve_integer_canvas_scale(
            400.0,
            900.0,
            1.0,
            [100.0, 100.0],
            CanvasScreenMatchMode::MatchWidthOrHeight,
            -0.5,
        )
        .scale_factor(),
        4
    );
    assert_eq!(
        resolve_integer_canvas_scale(
            400.0,
            900.0,
            1.0,
            [100.0, 100.0],
            CanvasScreenMatchMode::MatchWidthOrHeight,
            2.5,
        )
        .scale_factor(),
        9
    );

    // Zero, negative, NaN, and infinite extents or pixel scales never panic or yield NaN/Inf.
    for bad in [0.0_f32, -10.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let resolved = resolve_integer_canvas_scale(
            bad,
            bad,
            bad,
            [bad, bad],
            CanvasScreenMatchMode::MatchWidthOrHeight,
            0.5,
        );
        assert_eq!(resolved.scale_factor(), 1);
        assert_eq!(resolved.physical_size, [1.0, 1.0]);
        assert_eq!(resolved.layout_size, (1.0, 1.0));
    }

    // Tiny positive pixel_scale clamps to MIN_PIXEL_SCALE (0.0001) rather than underflowing to 0,
    // while huge viewports clamp physical_size to u32::MAX rather than overflowing f32.
    let tiny_scale = resolve_integer_canvas_scale(
        20_000_000.0,
        10_000_000.0,
        1.0e-9,
        [500.0, 500.0],
        CanvasScreenMatchMode::Expand,
        0.5,
    );
    assert_eq!(tiny_scale.physical_size, [2000.0, 1000.0]);
    assert_eq!(tiny_scale.scale_factor(), 2);

    let huge = resolve_integer_canvas_scale(
        f32::MAX,
        f32::MAX,
        2.0,
        [320.0, 180.0],
        CanvasScreenMatchMode::Expand,
        0.5,
    );
    assert!(huge.physical_size[0].is_finite() && huge.physical_size[1].is_finite());
    assert!(huge.layout_size.0.is_finite() && huge.layout_size.1.is_finite());
    assert!(huge.layout_size.0 >= 1.0 && huge.layout_size.1 >= 1.0);
}
