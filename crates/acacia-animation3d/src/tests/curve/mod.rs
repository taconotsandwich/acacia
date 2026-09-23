use super::*;
use std::f32::consts::FRAC_PI_2;

mod compression;

fn kf<T>(time: f32, value: T) -> Keyframe<T>
where
    T: Serialize,
{
    Keyframe { time, value }
}

#[test]
fn test_find_segment_basic() {
    let curve = AnimationCurve::new(
        vec![kf(0.0, 0.0_f32), kf(1.0, 1.0), kf(2.0, 2.0)],
        InterpolationMode::Linear,
    );

    // At start
    let (idx, alpha) = curve.find_segment(0.0);
    assert_eq!(idx, 0);
    assert!((alpha - 0.0).abs() < 1e-6);

    // Mid first segment
    let (idx, alpha) = curve.find_segment(0.5);
    assert_eq!(idx, 0);
    assert!((alpha - 0.5).abs() < 1e-6);

    // At second keyframe
    let (idx, alpha) = curve.find_segment(1.0);
    assert_eq!(idx, 0);
    assert!((alpha - 1.0).abs() < 1e-6);

    // Mid second segment
    let (idx, alpha) = curve.find_segment(1.5);
    assert_eq!(idx, 1);
    assert!((alpha - 0.5).abs() < 1e-6);

    // At last keyframe
    let (idx, alpha) = curve.find_segment(2.0);
    assert_eq!(idx, 1);
    assert!((alpha - 1.0).abs() < 1e-6);
}

#[test]
fn test_find_segment_clamp() {
    let curve = AnimationCurve::new(
        vec![kf(1.0, 0.0_f32), kf(2.0, 1.0), kf(3.0, 2.0)],
        InterpolationMode::Linear,
    );

    // Before first
    let (idx, alpha) = curve.find_segment(0.0);
    assert_eq!(idx, 0);
    assert!((alpha - 0.0).abs() < 1e-6);

    // After last
    let (idx, alpha) = curve.find_segment(99.0);
    assert_eq!(idx, 1);
    assert!((alpha - 1.0).abs() < 1e-6);
}

#[test]
fn test_new_sorts_keyframes_by_total_time_order() {
    let curve = AnimationCurve::new(
        vec![kf(2.0, 2.0_f32), kf(0.0, 0.0), kf(1.0, 1.0)],
        InterpolationMode::Linear,
    );

    assert_eq!(curve.key(0).unwrap().time, 0.0);
    assert_eq!(curve.key(1).unwrap().time, 1.0);
    assert_eq!(curve.key(2).unwrap().time, 2.0);
    assert!((curve.sample(0.5) - 0.5).abs() < 1e-6);
}

#[test]
fn test_nan_time_does_not_panic_segment_lookup() {
    let curve = AnimationCurve::new(
        vec![kf(0.0, 0.0_f32), kf(1.0, 1.0), kf(f32::NAN, 10.0)],
        InterpolationMode::Linear,
    );

    let (idx, alpha) = curve.find_segment(f32::NAN);
    assert_eq!(idx, 1);
    assert_eq!(alpha, 1.0);
    assert!((curve.sample(0.5) - 0.5).abs() < 1e-6);
}

#[test]
fn test_negative_nan_time_uses_total_order_without_panic() {
    let negative_nan = f32::from_bits(0xffc0_0000);
    let curve = AnimationCurve::new(
        vec![kf(1.0, 1.0_f32), kf(negative_nan, -1.0), kf(0.0, 0.0)],
        InterpolationMode::Linear,
    );

    assert!(curve.key(0).unwrap().time.is_nan());
    assert!((curve.sample(0.5) - 0.5).abs() < 1e-6);
}

#[test]
fn test_sample_f32_linear() {
    let curve = AnimationCurve::new(
        vec![kf(0.0, 1.0_f32), kf(1.0, 2.0)],
        InterpolationMode::Linear,
    );

    let v = curve.sample(0.5);
    assert!((v - 1.5).abs() < 1e-6);
}

/// Stepped keys at 0, 1 and 2 seconds: each value holds from its own key time
/// until the next key, the first holds before the curve and the last after it.
fn assert_step_holds_each_key_from_its_time<T>(
    values: [T; 3],
    sample: fn(&AnimationCurve<T>, f32) -> T,
) where
    T: CurveValue + PartialEq + std::fmt::Debug,
{
    let curve = AnimationCurve::new(
        values
            .iter()
            .enumerate()
            .map(|(index, &value)| kf(index as f32, value))
            .collect(),
        InterpolationMode::Step,
    );
    for (time, held) in [
        (-1.0, 0),
        (0.0, 0),
        (0.5, 0),
        (1.0_f32.next_down(), 0),
        (1.0, 1),
        (1.5, 1),
        (2.0_f32.next_down(), 1),
        (2.0, 2),
        (99.0, 2),
    ] {
        assert_eq!(sample(&curve, time), values[held], "at {time}");
    }
}

#[test]
fn test_sample_f32_step() {
    assert_step_holds_each_key_from_its_time([10.0_f32, 20.0, 30.0], AnimationCurve::<f32>::sample);
}

#[test]
fn test_sample_vec3_step() {
    assert_step_holds_each_key_from_its_time(
        [Vec3::X, Vec3::Y, Vec3::Z],
        AnimationCurve::<Vec3>::sample,
    );
}

#[test]
fn test_sample_quat_step() {
    assert_step_holds_each_key_from_its_time(
        [
            Quat::IDENTITY,
            Quat::from_rotation_y(FRAC_PI_2),
            Quat::from_rotation_x(FRAC_PI_2),
        ],
        AnimationCurve::<Quat>::sample,
    );
}

#[test]
fn test_sample_vec3_linear() {
    let curve = AnimationCurve::new(
        vec![
            kf(0.0, Vec3::new(0.0, 0.0, 0.0)),
            kf(1.0, Vec3::new(2.0, 4.0, 6.0)),
        ],
        InterpolationMode::Linear,
    );

    let v = curve.sample(0.5);
    assert!((v.x - 1.0).abs() < 1e-6);
    assert!((v.y - 2.0).abs() < 1e-6);
    assert!((v.z - 3.0).abs() < 1e-6);
}

#[test]
fn test_sample_quat_shortest_path() {
    // Two quaternions where dot product < 0 (representing the same
    // rotation but through the long path).
    let a = Quat::IDENTITY;
    // Rotate 90 degrees around Y, then negate to force dot < 0.
    let b_positive = Quat::from_rotation_y(FRAC_PI_2);
    let b = -b_positive; // dot(a, b) < 0

    assert!(a.dot(b) < 0.0, "precondition: dot should be negative");

    let curve = AnimationCurve::new(vec![kf(0.0, a), kf(1.0, b)], InterpolationMode::Linear);

    let mid = curve.sample(0.5);
    // The shortest-path slerp at t=0.5 should give the same result as
    // slerping towards the positive equivalent.
    let expected = a.slerp(b_positive, 0.5);
    let dot = mid.dot(expected).abs();
    assert!(
        dot > 0.999,
        "mid-point should match shortest-path slerp, dot={dot}"
    );
}

#[test]
fn test_single_keyframe() {
    let f32_curve = AnimationCurve::new(vec![kf(0.5, 42.0_f32)], InterpolationMode::Linear);
    assert!((f32_curve.sample(0.0) - 42.0).abs() < 1e-6);
    assert!((f32_curve.sample(1.0) - 42.0).abs() < 1e-6);

    let vec_curve = AnimationCurve::new(vec![kf(0.0, Vec3::ONE)], InterpolationMode::Linear);
    let v = vec_curve.sample(999.0);
    assert!((v - Vec3::ONE).length() < 1e-6);

    let quat_curve = AnimationCurve::new(vec![kf(0.0, Quat::IDENTITY)], InterpolationMode::Step);
    let q = quat_curve.sample(5.0);
    assert!(q.dot(Quat::IDENTITY).abs() > 0.999);
}
