use super::*;

const SHAPES: [CurveShape; 7] = [
    CurveShape::Linear,
    CurveShape::EaseIn,
    CurveShape::EaseOut,
    CurveShape::SCurve,
    CurveShape::Log,
    CurveShape::Exponential,
    CurveShape::Constant,
];

#[test]
fn every_shape_meets_its_ends_and_holds_them_outside_the_range() {
    for shape in SHAPES {
        assert_eq!(shape.sample(0.0), 0.0, "{shape:?}");
        assert!((shape.sample(1.0) - 1.0).abs() < 1e-12, "{shape:?}");
        assert_eq!(shape.sample(-0.5), shape.sample(0.0), "{shape:?}");
        assert_eq!(shape.sample(1.5), shape.sample(1.0), "{shape:?}");
    }
}

#[test]
fn linear_eases_and_s_curve_follow_their_polynomials() {
    for t in [0.1, 0.25, 0.5, 0.75, 0.9] {
        assert_eq!(CurveShape::Linear.sample(t), t);
        assert_eq!(CurveShape::EaseIn.sample(t), t * t);
        assert!(
            (CurveShape::EaseOut.sample(t) + CurveShape::EaseIn.sample(1.0 - t) - 1.0).abs() < 1e-12,
            "{t}"
        );
        let s = CurveShape::SCurve.sample(t);
        assert!((s - t * t * (3.0 - 2.0 * t)).abs() < 1e-12, "{t}: {s}");
        assert!((s + CurveShape::SCurve.sample(1.0 - t) - 1.0).abs() < 1e-12, "{t}: {s}");
    }
    assert_eq!(CurveShape::SCurve.sample(0.25), 0.156_25);
    assert_eq!(CurveShape::SCurve.sample(0.5), 0.5);
}

#[test]
fn log_rises_early_and_exponential_late_as_inverses_over_one_decade() {
    for t in [0.1, 0.25, 0.5, 0.75, 0.9] {
        let log = CurveShape::Log.sample(t);
        let exponential = CurveShape::Exponential.sample(t);
        assert!(log > t && exponential < t, "{t}: {log} {exponential}");
        assert!((CurveShape::Exponential.sample(log) - t).abs() < 1e-12, "{t}");
    }
    assert!((CurveShape::Log.sample(1.0 / 9.0) - 2f64.log10()).abs() < 1e-12);
}

#[test]
fn constant_holds_the_left_value_until_the_end() {
    for t in [0.0, 0.5, 0.999] {
        assert_eq!(CurveShape::Constant.sample(t), 0.0);
    }
    assert_eq!(CurveShape::Constant.sample(1.0), 1.0);
}

#[test]
fn only_the_default_linear_shape_is_linear() {
    assert_eq!(CurveShape::default(), CurveShape::Linear);
    for shape in SHAPES {
        assert_eq!(shape.is_linear(), shape == CurveShape::Linear);
    }
}
