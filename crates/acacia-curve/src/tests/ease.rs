use alloc::string::ToString;
use alloc::vec::Vec;

use crate::{CurveError, Ease, EaseDirection, StepPosition};

fn assert_close(actual: f32, expected: f32, what: &str) {
    assert!((actual - expected).abs() < 1e-5, "{what}: {actual} != {expected}");
}

fn critical_points(ease: Ease) -> Vec<f64> {
    let mut points = Vec::new();
    crate::engine::ease_push_critical_points(ease, &mut points).unwrap();
    points
}

/// The y of the bezier `(x1, y1, x2, y2)` where its x reaches `t`, found by bisection in f64.
fn bezier_y_at(x1: f64, x2: f64, t: f64) -> f64 {
    let component = |p1: f64, p2: f64, u: f64| {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
    };
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..60 {
        let mid = (lo + hi) / 2.0;
        if component(x1, x2, mid) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    component(0.0, 1.0, (lo + hi) / 2.0)
}

#[test]
fn ease_directions_decode_from_their_wire_bytes() {
    assert_eq!(crate::engine::ease_direction_from_u8(0), Some(EaseDirection::In));
    assert_eq!(crate::engine::ease_direction_from_u8(1), Some(EaseDirection::Out));
    assert_eq!(crate::engine::ease_direction_from_u8(2), Some(EaseDirection::InOut));
    assert_eq!(crate::engine::ease_direction_from_u8(3), None);
}

#[test]
fn every_built_in_ease_is_found_by_its_own_name() {
    for &ease in Ease::BUILT_IN_ALL {
        let name = ease.built_in_name().unwrap_or_else(|| panic!("{ease:?} has no name"));
        assert_eq!(Ease::from_name(name), Some(ease), "{name}");
    }
    assert_eq!(Ease::from_name("in_back"), Some(Ease::InBack));
    assert_eq!(Ease::from_name("in_out_quint"), Some(Ease::InOutQuint));
}

#[test]
fn eases_match_their_closed_forms_between_the_endpoints() {
    let cases = [
        (Ease::InOutExpo, 0.25, 0.015_625),
        (Ease::InOutExpo, 0.75, 0.984_375),
        (Ease::InOutCirc, 0.25, 0.066_987_3),
        (Ease::InOutCirc, 0.75, 0.933_012_7),
        (Ease::OutElastic, 0.5, 1.015_625),
        (Ease::InOutElastic, 0.25, 0.011_969_444),
        (Ease::InOutElastic, 0.75, 0.988_030_56),
        (Ease::OutBounce, 0.5, 0.765_625),
        (Ease::Spring, 0.5, 0.964_795_2),
    ];
    for (ease, t, expected) in cases {
        assert_close(ease.evaluate(t), expected, &alloc::format!("{ease:?} at {t}"));
    }
}

#[test]
fn back_and_elastic_with_the_classic_parameters_trace_the_built_in_eases() {
    let pairs = [
        (Ease::back(EaseDirection::In, 1.701_58).unwrap(), Ease::InBack),
        (Ease::back(EaseDirection::Out, 1.701_58).unwrap(), Ease::OutBack),
        (Ease::back(EaseDirection::InOut, 1.701_58).unwrap(), Ease::InOutBack),
        (Ease::elastic(EaseDirection::In, 1.0, 0.3).unwrap(), Ease::InElastic),
        (Ease::elastic(EaseDirection::Out, 1.0, 0.3).unwrap(), Ease::OutElastic),
        (
            Ease::elastic(EaseDirection::InOut, 1.0, 0.45).unwrap(),
            Ease::InOutElastic,
        ),
    ];
    for (parameterized, built_in) in pairs {
        for t in [0.2, 0.45, 0.55, 0.8] {
            assert_close(
                parameterized.evaluate(t),
                built_in.evaluate(t),
                &alloc::format!("{parameterized:?} against {built_in:?} at {t}"),
            );
        }
    }
}

#[test]
fn cubic_bezier_eases_land_on_the_curve_where_x_reaches_the_input() {
    for (x1, x2, t) in [
        (0.0, 0.1, 0.08),
        (0.5, 0.25, 0.39),
        (0.0, 0.1, 0.0001),
        (0.9, 1.0, 0.9999),
    ] {
        let ease = Ease::cubic_bezier(x1, 0.0, x2, 1.0).unwrap();
        let expected = bezier_y_at(f64::from(x1), f64::from(x2), f64::from(t));
        let actual = f64::from(ease.evaluate(t));
        assert!(
            (actual - expected).abs() < 1e-5,
            "{ease:?} at {t}: {actual} != {expected}"
        );
    }
}

#[test]
fn out_bounce_turns_where_each_bounce_lands_and_peaks() {
    let expected: Vec<f64> = [1.0, 1.5, 2.0, 2.25, 2.5, 2.625].iter().map(|v| v / 2.75).collect();
    assert_eq!(critical_points(Ease::OutBounce), expected);
}

#[test]
fn back_eases_turn_where_their_overshoot_peaks() {
    let in_back = critical_points(Ease::InBack);
    assert_eq!(in_back.len(), 1, "{in_back:?}");
    assert!((in_back[0] - 0.419_897_5).abs() < 1e-6, "{in_back:?}");

    let in_out = critical_points(Ease::InOutBack);
    assert_eq!(in_out.len(), 2, "{in_out:?}");
    assert!((in_out[0] - 0.240_609_6).abs() < 1e-6, "{in_out:?}");
    assert!((in_out[1] - 0.759_390_4).abs() < 1e-6, "{in_out:?}");
}

#[test]
fn in_elastic_turns_every_half_period() {
    let points = critical_points(Ease::InElastic);
    assert_eq!(points.len(), 6, "{points:?}");
    for (index, point) in points.iter().enumerate() {
        let expected = 0.115_260_114_346_405 + 0.15 * index as f64;
        assert!((point - expected).abs() < 1e-9, "{points:?}");
    }
}

#[test]
fn a_bezier_whose_rise_degenerates_to_a_quadratic_reports_its_single_turn() {
    // Here 1 + 3 * y1 - 3 * y2 is -2^-49, so the u^2 term of y'(u) vanishes and
    // y'(u) = b * u + c turns once, at u = -c / b, just after the start.
    let y1 = -11_184_811.0_f32 * 2.0_f32.powi(-49);
    let y2 = 11_184_810.0_f32 * 2.0_f32.powi(-25);
    let points = critical_points(Ease::cubic_bezier(0.25, y1, 0.75, y2).unwrap());
    assert_eq!(points.len(), 1, "{points:?}");
    assert!(points[0] > 0.0 && points[0] < 1e-6, "{points:?}");
}

#[test]
fn built_in_indices_round_trip_and_parameterized_eases_have_none() {
    for (index, ease) in Ease::BUILT_IN_ALL.iter().copied().enumerate() {
        assert_eq!(ease.built_in_index(), Some(index as u8));
        assert_eq!(Ease::from_built_in_index(index as u8), Some(ease));
    }
    assert_eq!(Ease::CSS_EASE.built_in_index(), None);
    assert_eq!(Ease::back(EaseDirection::In, 1.0).unwrap().built_in_index(), None);
}

#[test]
fn a_saved_ease_reads_back_and_one_with_bad_parameters_is_refused() {
    let saved = [
        (Ease::InOutQuad, r#""InOutQuad""#),
        (
            Ease::steps(3, StepPosition::JumpEnd).unwrap(),
            r#"{"Steps":{"count":3,"position":"JumpEnd"}}"#,
        ),
        (
            Ease::back(EaseDirection::Out, 0.5).unwrap(),
            r#"{"Back":{"direction":"Out","overshoot":0.5}}"#,
        ),
    ];
    for (ease, text) in saved {
        assert_eq!(serde_json::to_string(&ease).unwrap(), text);
        assert_eq!(serde_json::from_str::<Ease>(text).unwrap(), ease);
    }
    for (text, error) in [
        (
            r#"{"Back":{"direction":"Out","overshoot":-0.5}}"#,
            CurveError::NegativeOvershoot,
        ),
        (
            r#"{"Elastic":{"direction":"In","amplitude":0.0,"period":1.0}}"#,
            CurveError::InvalidAmplitude,
        ),
        (
            r#"{"CubicBezier":{"x1":2.0,"y1":0.0,"x2":0.5,"y2":1.0}}"#,
            CurveError::InvalidBezierX,
        ),
        (
            r#"{"Steps":{"count":0,"position":"JumpEnd"}}"#,
            CurveError::InvalidStepCount,
        ),
    ] {
        let refused = serde_json::from_str::<Ease>(text).unwrap_err().to_string();
        assert!(refused.contains(&error.to_string()), "{text}: {refused}");
    }
}
