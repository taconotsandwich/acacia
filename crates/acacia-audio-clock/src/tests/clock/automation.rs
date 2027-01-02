use super::*;
use acacia_audio_effects::CurveShape;

fn point(dsp_sample: u64, value: f32, shape: CurveShape) -> AudioAutomationPoint {
    AudioAutomationPoint {
        dsp_sample,
        value,
        shape,
    }
}

fn linear(dsp_sample: u64, value: f32) -> AudioAutomationPoint {
    point(dsp_sample, value, CurveShape::Linear)
}

fn curve_bytes(points: usize) -> u64 {
    (arc_storage_bytes::<Points>() + points * size_of::<AudioAutomationPoint>()) as u64
}

#[test]
fn a_curve_holds_its_end_values_and_eases_from_each_point_to_the_next() {
    let memory = AudioMemory::default();
    let curve = AutomationCurve::new(
        &[
            linear(100, 0.0),
            linear(200, 1.0),
            point(300, 3.0, CurveShape::EaseIn),
            linear(400, 7.0),
        ],
        &memory,
    )
    .unwrap();
    let values = [0, 100, 150, 200, 250, 350, 400, 10_000].map(|sample| curve.value_at(sample));
    assert_eq!(
        values,
        [0.0, 0.0, 0.5, 1.0, 2.0, 4.0, 7.0, 7.0].map(Some),
        "the ease-in segment is a quarter of the way at its midpoint"
    );
    assert_eq!(curve.bounds(), Some((0.0, 7.0)));
    assert_eq!(AutomationCurve::default().value_at(0), None);
    assert_eq!(AutomationCurve::default().bounds(), None);
}

#[test]
fn a_disabled_curve_has_no_points_value_or_bounds() {
    let memory = AudioMemory::default();
    let mut curve = AutomationCurve::new(&[linear(0, -2.0), linear(10, 3.0)], &memory).unwrap();
    curve.disable();
    assert_eq!(curve.points(), []);
    assert_eq!(curve.value_at(5), None);
    assert_eq!(curve.bounds(), None);
    assert!(curve.validate_range(0.0, 1.0).is_ok());
}

#[test]
fn a_new_point_goes_in_sample_order_or_replaces_the_point_at_its_sample() {
    let memory = AudioMemory::default();
    let curve = AutomationCurve::new(&[linear(100, 0.0), linear(300, 1.0)], &memory).unwrap();
    let inserted = curve.with_point(linear(200, 0.25), &memory).unwrap();
    assert_eq!(
        inserted.points(),
        [linear(100, 0.0), linear(200, 0.25), linear(300, 1.0)]
    );
    let replaced = inserted.with_point(linear(200, -0.5), &memory).unwrap();
    assert_eq!(
        replaced.points(),
        [linear(100, 0.0), linear(200, -0.5), linear(300, 1.0)]
    );
    assert_eq!(replaced.bounds(), Some((-0.5, 1.0)));
    assert_eq!(curve.points(), [linear(100, 0.0), linear(300, 1.0)]);
    drop((curve, inserted));
    assert_eq!(memory.usage(None).reserved_bytes, curve_bytes(3));
    drop(replaced);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn points_must_be_finite_in_strictly_rising_samples_and_within_the_limit() {
    let memory = AudioMemory::default();
    let refuse = |points: &[AudioAutomationPoint]| {
        assert!(matches!(
            AutomationCurve::validate_points(points),
            Err(AudioError::InvalidParameter {
                name: "automation points",
                ..
            })
        ));
        assert!(AutomationCurve::new(points, &memory).is_err());
    };
    refuse(&[linear(0, f32::NAN)]);
    refuse(&[linear(0, 0.0), linear(1, f32::INFINITY)]);
    refuse(&[linear(10, 0.0), linear(10, 1.0)]);
    refuse(&[linear(10, 0.0), linear(5, 1.0)]);
    let mut points = (0..AutomationCurve::MAX_POINTS as u64)
        .map(|sample| linear(sample, 0.0))
        .collect::<Vec<_>>();
    assert!(AutomationCurve::validate_points(&points).is_ok());
    points.push(linear(AutomationCurve::MAX_POINTS as u64, 0.0));
    refuse(&points);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn a_range_admits_values_on_its_limits_and_refuses_values_beyond_them() {
    let memory = AudioMemory::default();
    let on_limits = [linear(0, -1.0), linear(1, 1.0)];
    assert!(AutomationCurve::validate_points_range(&on_limits, -1.0, 1.0).is_ok());
    assert!(AutomationCurve::validate_points_range(&[], -1.0, 1.0).is_ok());
    let curve = AutomationCurve::new(&on_limits, &memory).unwrap();
    assert!(curve.validate_range(-1.0, 1.0).is_ok());
    for points in [[linear(0, -1.5), linear(1, 0.0)], [linear(0, 0.0), linear(1, 1.5)]] {
        assert!(matches!(
            AutomationCurve::validate_points_range(&points, -1.0, 1.0),
            Err(AudioError::InvalidParameter {
                name: "automation points",
                ..
            })
        ));
        let curve = AutomationCurve::new(&points, &memory).unwrap();
        assert!(curve.validate_range(-1.0, 1.0).is_err());
        assert!(curve.validate_range(-2.0, 2.0).is_ok());
    }
    assert!(AutomationCurve::validate_points_range(&[linear(0, f32::NAN)], -1.0, 1.0).is_err());
}
