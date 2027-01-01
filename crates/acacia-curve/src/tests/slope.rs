use crate::{Ease, EaseDirection, StepPosition};

/// The slope of `ease` at `t` by a central difference in `f64` over its `f32` values.
fn measured_slope(ease: Ease, t: f32) -> f32 {
    let h = 1e-3_f32;
    let rise = f64::from(ease.evaluate(t + h)) - f64::from(ease.evaluate(t - h));
    (rise / f64::from(2.0 * h)) as f32
}

fn assert_slope(ease: Ease, t: f32) {
    let slope = ease.slope(t);
    let measured = measured_slope(ease, t);
    let tolerance = 1e-2 * slope.abs().max(1.0);
    assert!(
        (slope - measured).abs() < tolerance,
        "{ease:?} at {t}: slope {slope}, measured {measured}"
    );
}

/// Progress points away from every ease's joints and jumps.
const PROGRESS: [f32; 6] = [0.1, 0.3, 0.45, 0.55, 0.7, 0.9];

#[test]
fn every_built_in_ease_rises_at_the_slope_its_values_show() {
    for &ease in Ease::BUILT_IN_ALL {
        for t in PROGRESS {
            assert_slope(ease, t);
        }
    }
}

#[test]
fn parameterized_eases_rise_at_the_slope_their_values_show() {
    let eases = [
        Ease::back(EaseDirection::In, 2.5).unwrap(),
        Ease::back(EaseDirection::Out, 2.5).unwrap(),
        Ease::back(EaseDirection::InOut, 2.5).unwrap(),
        Ease::elastic(EaseDirection::In, 1.5, 0.4).unwrap(),
        Ease::elastic(EaseDirection::Out, 1.5, 0.4).unwrap(),
        Ease::elastic(EaseDirection::InOut, 1.5, 0.4).unwrap(),
        Ease::CSS_EASE,
        Ease::EASE_IN_OUT,
        Ease::cubic_bezier(0.3, -0.4, 0.6, 1.5).unwrap(),
        Ease::Steps {
            count: 4,
            position: StepPosition::JumpEnd,
        },
    ];
    for ease in eases {
        for t in PROGRESS {
            assert_slope(ease, t);
        }
    }
}

#[test]
fn end_slopes_follow_each_ease_into_its_keys() {
    assert_eq!(Ease::Linear.slope(0.0), 1.0);
    assert_eq!(Ease::InQuad.slope(0.0), 0.0);
    assert_eq!(Ease::InQuad.slope(1.0), 2.0);
    assert_eq!(Ease::OutCubic.slope(0.0), 3.0);
    assert_eq!(Ease::OutCubic.slope(1.0), 0.0);
    assert_eq!(Ease::InOutQuart.slope(1.0), 0.0);
    assert_eq!(Ease::OutCirc.slope(0.0), f32::INFINITY);
    assert_eq!(Ease::InCirc.slope(1.0), f32::INFINITY);
    assert_eq!(Ease::InOutCirc.slope(0.0), 0.0);
    assert_eq!(
        Ease::Steps {
            count: 3,
            position: StepPosition::JumpStart
        }
        .slope(0.0),
        0.0
    );
    assert_eq!(Ease::SMOOTH_STEP.slope(0.0), 0.0);
    assert_eq!(Ease::SMOOTH_STEP.slope(1.0), 0.0);
    assert_eq!(Ease::Linear.slope(f32::NAN), 0.0);
    assert_eq!(
        Ease::InQuad.slope(3.0),
        2.0,
        "progress past the end reads the end slope"
    );
}

#[test]
fn a_css_ease_that_pauses_on_both_axes_takes_its_end_slope_from_the_bend() {
    // ease-out leaves along (0, 0) -> (0.58, 1): its first handle sits on the start.
    let ease_out = Ease::EASE_OUT.slope(0.0);
    assert!((ease_out - 1.0 / 0.58).abs() < 1e-5, "ease-out starts at {ease_out}");
    let ease_in = Ease::EASE_IN.slope(1.0);
    assert!((ease_in - 1.0 / 0.58).abs() < 1e-5, "ease-in ends at {ease_in}");
    let straight = Ease::cubic_bezier(0.0, 0.0, 1.0, 1.0).unwrap().slope(0.0);
    assert!((straight - 1.0).abs() < 1e-6, "a straight pause starts at {straight}");
}
