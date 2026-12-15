use super::*;
use acacia_ui_api::{UIAngle, UIRadialGradientShape};

#[test]
fn repeating_gradient_preserves_stop_bounds_and_wraps_periodically() {
    let stops = [stop(RED, 0.1), stop(BLUE, 0.3)];
    let gradient = NormalizedGradient::normalize_with(linear(), &stops, true, GradientColorSpace::Srgb)
        .expect("repeating stops normalize");
    assert!(gradient.is_repeating());
    assert_positions(&gradient, &[0.1, 0.3]);

    let at_start = gradient.evaluate(0.1);
    let at_repeat = gradient.evaluate(0.3);
    assert!((at_start[0] - 1.0).abs() < 1e-4 && (at_repeat[0] - 1.0).abs() < 1e-4);

    let at_mid = gradient.evaluate(0.4);
    assert!((at_mid[0] - 0.5).abs() < 1e-4 && (at_mid[2] - 0.5).abs() < 1e-4);
}

#[test]
fn color_spaces_produce_distinct_midpoints() {
    let stops = [unplaced(RED), unplaced(BLUE)];
    let srgb = NormalizedGradient::normalize_with(linear(), &stops, false, GradientColorSpace::Srgb).unwrap();
    let linear_space =
        NormalizedGradient::normalize_with(linear(), &stops, false, GradientColorSpace::SrgbLinear).unwrap();
    let oklab = NormalizedGradient::normalize_with(linear(), &stops, false, GradientColorSpace::Oklab).unwrap();
    let oklch = NormalizedGradient::normalize_with(linear(), &stops, false, GradientColorSpace::Oklch).unwrap();

    let mid_srgb = srgb.evaluate(0.5);
    let mid_lin = linear_space.evaluate(0.5);
    let mid_lab = oklab.evaluate(0.5);
    let mid_lch = oklch.evaluate(0.5);

    assert!((mid_srgb[0] - 0.5).abs() < 1e-4 && (mid_srgb[2] - 0.5).abs() < 1e-4);
    // Midpoint in linear sRGB encoded back to sRGB is brighter (~0.735) than sRGB midpoint (0.5).
    assert!(mid_lin[0] > 0.7 && mid_lin[2] > 0.7);
    // Oklch sweeps hue around the wheel through magenta/violet, distinct from straight Oklab.
    assert!((mid_lch[1] - mid_lab[1]).abs() > 0.01 || (mid_lch[0] - mid_lab[0]).abs() > 0.01);
}

#[test]
fn analytic_gradient_evaluation_matches_conic_and_radial_geometry() {
    let conic = NormalizedGradient::normalize(
        GradientGeometry::Conic {
            from: UIAngle::ZERO,
            center: [0.5, 0.5],
        },
        &[stop(RED, 0.25), stop(BLUE, 0.25)],
    )
    .unwrap();
    assert_eq!(conic.evaluate_at([100.0, 100.0], [75.0, 25.0]), RED);
    assert_eq!(conic.evaluate_at([100.0, 100.0], [75.0, 75.0]), BLUE);

    let circle = NormalizedGradient::normalize(
        GradientGeometry::Radial {
            shape: UIRadialGradientShape::Circle,
            center: [0.5, 0.5],
        },
        &[stop(RED, 0.5), stop(BLUE, 0.5)],
    )
    .unwrap();
    assert_eq!(circle.evaluate_at([64.0, 64.0], [32.0, 32.0]), RED);
    assert_eq!(circle.evaluate_at([64.0, 64.0], [8.0, 8.0]), BLUE);
}

/// Every space weights a stop's channels by its alpha on the way in and
/// divides the alpha back out on the way out, and converts into its own
/// coordinates and back again, so a run between two stops of one translucent
/// colour is that colour all the way along whichever space it is mixed in.
#[test]
fn a_run_between_two_stops_of_one_translucent_colour_keeps_that_colour_in_every_space() {
    const AMBER: [f32; 4] = [0.8, 0.4, 0.2, 0.5];
    for space in [
        GradientColorSpace::Srgb,
        GradientColorSpace::SrgbLinear,
        GradientColorSpace::Oklab,
        GradientColorSpace::Oklch,
    ] {
        let gradient =
            NormalizedGradient::normalize_with(linear(), &[stop(AMBER, 0.0), stop(AMBER, 1.0)], false, space)
                .expect("two stops normalize");
        for along in [0.25, 0.5, 0.75] {
            let color = gradient.evaluate(along);
            assert!(
                color
                    .iter()
                    .zip(AMBER)
                    .all(|(found, expected)| (found - expected).abs() < 1e-3),
                "{space:?} at {along}: {color:?} is not {AMBER:?}"
            );
        }
    }
}
