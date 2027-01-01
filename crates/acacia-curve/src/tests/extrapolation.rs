use alloc::string::String;
use alloc::vec;
use core::f32::consts::{FRAC_PI_2, PI};

use acacia_core::{Color, Quaternion, Vector3, Vector4};
use acacia_value::{Length, LengthUnit, Value};

use crate::engine::wrap_time;
use crate::{Curve, CurveExtrapolation, CurveInterpolation, CurveKey, Ease};

fn assert_close(actual: f32, expected: f32, what: &str) {
    assert!((actual - expected).abs() < 1e-5, "{what}: {actual} != {expected}");
}

/// The line `2 * (t - 1)` keyed at `t = 1` and `t = 3`.
fn ramp(pre: CurveExtrapolation, post: CurveExtrapolation) -> Curve<f32> {
    Curve::new(
        vec![CurveKey::new(1.0, 0.0), CurveKey::new(3.0, 4.0)],
        CurveInterpolation::Linear,
    )
    .unwrap()
    .with_pre_extrapolation(pre)
    .with_post_extrapolation(post)
}

fn assert_turned(actual: Quaternion, expected: Quaternion) {
    assert!(actual.dot(expected).abs() > 1.0 - 1e-6, "{actual:?} != {expected:?}");
}

fn extrapolated<T: crate::CurveValue>(curve: Curve<T>, extrapolation: CurveExtrapolation) -> Curve<T> {
    curve
        .with_pre_extrapolation(extrapolation)
        .with_post_extrapolation(extrapolation)
}

#[test]
fn a_new_curve_holds_its_end_values() {
    let curve = Curve::from_pairs([(1.0, 0.0_f32), (3.0, 4.0)]).unwrap();
    assert_eq!(curve.pre_extrapolation(), CurveExtrapolation::Clamp);
    assert_eq!(curve.post_extrapolation(), CurveExtrapolation::Clamp);
    assert_eq!(curve.sample(-5.0), 0.0);
    assert_eq!(curve.sample(9.0), 4.0);
}

#[test]
fn loop_reads_the_keyed_range_again_on_both_sides() {
    let curve = ramp(CurveExtrapolation::Loop, CurveExtrapolation::Loop);
    assert_eq!(curve.sample(3.0), 4.0, "the last key itself is inside the keys");
    assert_eq!(curve.sample(4.0), curve.sample(2.0));
    assert_eq!(curve.sample(5.5), curve.sample(1.5));
    assert_eq!(curve.sample(5.0), 0.0, "each repeat starts over at the first key");
    assert_eq!(curve.sample(0.0), curve.sample(2.0));
    assert_eq!(curve.sample(-2.5), curve.sample(1.5));
}

#[test]
fn ping_pong_runs_every_other_repeat_backwards() {
    let curve = ramp(CurveExtrapolation::PingPong, CurveExtrapolation::PingPong);
    assert_eq!(curve.sample(4.0), curve.sample(2.0));
    assert_eq!(curve.sample(4.5), curve.sample(1.5));
    assert_eq!(curve.sample(5.0), 0.0);
    assert_eq!(
        curve.sample(5.5),
        curve.sample(1.5),
        "the second repeat runs forwards again"
    );
    assert_eq!(curve.sample(0.5), curve.sample(1.5));
    assert_eq!(curve.sample(-1.0), 4.0, "one range before the first key reads the last");
}

#[test]
fn loop_with_offset_climbs_by_the_keyed_change_each_repeat() {
    let curve = ramp(CurveExtrapolation::LoopWithOffset, CurveExtrapolation::LoopWithOffset);
    for time in [-3.0, -0.5, 0.0, 3.5, 5.0, 8.25] {
        assert_close(curve.sample(time), 2.0 * (time - 1.0), "the ramp continues");
    }
    let stepped = Curve::new(
        vec![
            CurveKey::new(0.0, 1.0_f32),
            CurveKey::new(1.0, 3.0),
            CurveKey::new(2.0, 2.0),
        ],
        CurveInterpolation::Step,
    )
    .unwrap();
    let stepped = extrapolated(stepped, CurveExtrapolation::LoopWithOffset);
    assert_eq!(
        stepped.sample(2.5),
        2.0,
        "a repeat of a stepped curve shifts by last minus first"
    );
    assert_eq!(stepped.sample(3.5), 4.0);
    assert_eq!(stepped.sample(-0.5), 2.0);
}

#[test]
fn each_side_follows_its_own_extrapolation() {
    let curve = ramp(CurveExtrapolation::Clamp, CurveExtrapolation::Linear);
    assert_eq!(curve.sample(-4.0), 0.0);
    assert_eq!(curve.sample(5.0), 8.0);
    let curve = ramp(CurveExtrapolation::Linear, CurveExtrapolation::Clamp);
    assert_eq!(curve.sample(0.0), -2.0);
    assert_eq!(curve.sample(5.0), 4.0);
}

#[test]
fn linear_follows_the_slope_at_each_end_key() {
    let hermite = Curve::new(
        vec![
            CurveKey::hermite(0.0, 0.0_f32, 0.0, 1.0),
            CurveKey::hermite(1.0, 1.0, 3.0, 0.0),
        ],
        CurveInterpolation::CubicHermite,
    )
    .unwrap();
    let hermite = extrapolated(hermite, CurveExtrapolation::Linear);
    assert_close(hermite.sample(-1.0), -1.0, "before the first key along its out tangent");
    assert_close(hermite.sample(2.0), 4.0, "after the last key along its in tangent");

    // The last Catmull-Rom segment through 1 and 4, with 0 before it, leaves its end key at
    // half the spread from 1 to 4 per key.
    let spline = Curve::new(
        vec![
            CurveKey::new(0.0, 0.0_f32),
            CurveKey::new(1.0, 1.0),
            CurveKey::new(2.0, 4.0),
        ],
        CurveInterpolation::CubicSpline,
    )
    .unwrap();
    let spline = extrapolated(spline, CurveExtrapolation::Linear);
    assert_close(spline.sample(3.0), 5.5, "after the last spline key");
    assert_close(spline.sample(-1.0), -0.5, "before the first spline key");

    let eased = Curve::new(
        vec![CurveKey::with_ease(0.0, 0.0_f32, Ease::InQuad), CurveKey::new(2.0, 1.0)],
        CurveInterpolation::Linear,
    )
    .unwrap();
    let eased = extrapolated(eased, CurveExtrapolation::Linear);
    assert_close(eased.sample(3.0), 2.0, "an ease-in ends at twice the straight slope");
    assert_close(eased.sample(-1.0), 0.0, "an ease-in starts flat");

    let vertical = Curve::new(
        vec![
            CurveKey::with_ease(0.0, 0.0_f32, Ease::OutCirc),
            CurveKey::new(1.0, 1.0),
        ],
        CurveInterpolation::Linear,
    )
    .unwrap();
    let vertical = extrapolated(vertical, CurveExtrapolation::Linear);
    assert_eq!(vertical.sample(-1.0), 0.0, "a vertical start holds the end value");

    let stepped = Curve::new(
        vec![CurveKey::new(0.0, 1.0_f32), CurveKey::new(1.0, 3.0)],
        CurveInterpolation::Step,
    )
    .unwrap();
    let stepped = extrapolated(stepped, CurveExtrapolation::Linear);
    assert_eq!(stepped.sample(-2.0), 1.0, "a stepped curve does not slope");
    assert_eq!(stepped.sample(4.0), 3.0);
}

#[test]
fn extrapolation_holds_the_ends_of_curves_it_cannot_repeat() {
    let single = extrapolated(Curve::constant(7.0_f32).unwrap(), CurveExtrapolation::Linear);
    assert_eq!(single.sample(-3.0), 7.0);
    assert_eq!(single.sample(3.0), 7.0);
    let empty = extrapolated(Curve::<f32>::default(), CurveExtrapolation::Loop);
    assert_eq!(empty.sample(1.0), 0.0);
    let instant = extrapolated(
        crate::engine::curve_from_unchecked_keys(
            vec![CurveKey::new(1.0, 2.0_f32), CurveKey::new(1.0, 5.0)],
            CurveInterpolation::Linear,
        ),
        CurveExtrapolation::Loop,
    );
    assert_eq!(
        instant.sample(3.0),
        5.0,
        "keys that share one time have no range to repeat"
    );
    assert_eq!(instant.sample(-1.0), 2.0);
    let curve = ramp(CurveExtrapolation::Loop, CurveExtrapolation::Linear);
    assert_eq!(curve.sample(f32::INFINITY), 4.0);
    assert_eq!(curve.sample(f32::NEG_INFINITY), 0.0);
}

#[test]
fn rotations_repeat_and_keep_turning() {
    let quarter = Quaternion::create_from_axis_angle(Vector3::UNIT_Z, FRAC_PI_2);
    let curve = Curve::new(
        vec![CurveKey::new(0.0, Quaternion::IDENTITY), CurveKey::new(1.0, quarter)],
        CurveInterpolation::Linear,
    )
    .unwrap();
    let turning = extrapolated(curve.clone(), CurveExtrapolation::Linear);
    assert_turned(
        turning.sample(2.0),
        Quaternion::create_from_axis_angle(Vector3::UNIT_Z, PI),
    );
    assert_turned(
        turning.sample(-1.0),
        Quaternion::create_from_axis_angle(Vector3::UNIT_Z, -FRAC_PI_2),
    );
    let climbing = extrapolated(curve.clone(), CurveExtrapolation::LoopWithOffset);
    assert_turned(
        climbing.sample(1.5),
        Quaternion::create_from_axis_angle(Vector3::UNIT_Z, 0.75 * PI),
    );
    let looping = extrapolated(curve, CurveExtrapolation::Loop);
    assert_eq!(looping.sample(1.5), looping.sample(0.5));
}

#[test]
fn colors_continue_in_linear_light() {
    let dim = Color::from_linear(Vector4::new(0.1, 0.1, 0.1, 1.0));
    let lit = Color::from_linear(Vector4::new(0.3, 0.2, 0.1, 1.0));
    let curve = Curve::new(
        vec![CurveKey::new(0.0, dim), CurveKey::new(1.0, lit)],
        CurveInterpolation::Linear,
    )
    .unwrap();
    let climbing = extrapolated(curve.clone(), CurveExtrapolation::LoopWithOffset).sample(1.5);
    let expected = Vector4::new(0.4, 0.25, 0.1, 1.0);
    assert!((climbing.to_linear() - expected).length() < 1e-4, "{climbing:?}");
    let line = extrapolated(curve, CurveExtrapolation::Linear).sample(-0.25);
    let expected = Vector4::new(0.05, 0.075, 0.1, 1.0);
    assert!((line.to_linear() - expected).length() < 1e-4, "{line:?}");
}

#[test]
fn lengths_continue_in_their_unit_and_dynamic_values_by_shape() {
    let lengths = Curve::new(
        vec![
            CurveKey::new(0.0, Length::new(1.0, LengthUnit::Percent)),
            CurveKey::new(1.0, Length::new(3.0, LengthUnit::Percent)),
        ],
        CurveInterpolation::Linear,
    )
    .unwrap();
    let line = extrapolated(lengths, CurveExtrapolation::Linear).sample(2.0);
    assert_eq!(line, Length::new(5.0, LengthUnit::Percent));

    let floats = Curve::new(
        vec![
            CurveKey::new(0.0, Value::Float(1.0)),
            CurveKey::new(1.0, Value::Float(2.0)),
        ],
        CurveInterpolation::Linear,
    )
    .unwrap();
    assert_eq!(
        extrapolated(floats, CurveExtrapolation::LoopWithOffset).sample(2.5),
        Value::Float(3.5)
    );
    let vectors = Curve::new(
        vec![
            CurveKey::new(0.0, Value::Vec3(Vector3::ZERO)),
            CurveKey::new(2.0, Value::Vec3(Vector3::UNIT_X)),
        ],
        CurveInterpolation::Linear,
    )
    .unwrap();
    assert_eq!(
        extrapolated(vectors, CurveExtrapolation::Linear).sample(4.0),
        Value::Vec3(Vector3::UNIT_X * 2.0)
    );
    let words = Curve::new(
        vec![
            CurveKey::new(0.0, Value::String(String::from("a"))),
            CurveKey::new(1.0, Value::String(String::from("b"))),
        ],
        CurveInterpolation::Linear,
    )
    .unwrap();
    let words = extrapolated(words, CurveExtrapolation::LoopWithOffset);
    assert_eq!(
        words.sample(1.25),
        Value::String(String::from("a")),
        "a discrete repeat cannot shift"
    );
    assert_eq!(words.sample(1.75), Value::String(String::from("b")));
}

#[test]
fn a_stepped_read_wraps_its_time_into_the_keys() {
    use CurveExtrapolation::{Clamp, Linear, Loop, LoopWithOffset, PingPong};
    assert_eq!(wrap_time(1.0, 3.0, Clamp, Clamp, 0.0), 1.0);
    assert_eq!(wrap_time(1.0, 3.0, Clamp, Clamp, 2.5), 2.5);
    assert_eq!(wrap_time(1.0, 3.0, Clamp, Loop, 4.5), 2.5);
    assert_eq!(wrap_time(1.0, 3.0, Loop, Clamp, 4.5), 3.0);
    assert_eq!(wrap_time(1.0, 3.0, PingPong, PingPong, 4.5), 1.5);
    assert_eq!(wrap_time(1.0, 3.0, LoopWithOffset, Clamp, -0.5), 1.5);
    assert_eq!(wrap_time(1.0, 3.0, Linear, Linear, -7.0), 1.0);
    assert_eq!(wrap_time(1.0, 3.0, Linear, Linear, 7.0), 3.0);
}

#[test]
fn extrapolation_round_trips_and_is_left_out_of_text_when_it_holds() {
    let held = ramp(CurveExtrapolation::Clamp, CurveExtrapolation::Clamp);
    let text = serde_json::to_string(&held).unwrap();
    assert!(!text.contains("extrapolation"), "{text}");

    let repeating = ramp(CurveExtrapolation::PingPong, CurveExtrapolation::LoopWithOffset);
    let text = serde_json::to_string(&repeating).unwrap();
    assert!(text.contains(r#""pre_extrapolation":"PingPong""#), "{text}");
    assert!(text.contains(r#""post_extrapolation":"LoopWithOffset""#), "{text}");
    let read: Curve<f32> = serde_json::from_str(&text).unwrap();
    assert_eq!(read, repeating);
    assert_ne!(read, held);

    let toml_text = toml::to_string(&repeating).unwrap();
    let read: Curve<f32> = toml::from_str(&toml_text).unwrap();
    assert_eq!(read, repeating);

    let duplicate = r#"{"keys":[],"post_extrapolation":"Loop","post_extrapolation":"Clamp"}"#;
    assert!(serde_json::from_str::<Curve<f32>>(duplicate).is_err());
    let unknown = r#"{"keys":[],"post_extrapolation":"Bounce"}"#;
    assert!(serde_json::from_str::<Curve<f32>>(unknown).is_err());
}

#[test]
fn extrapolation_wire_bytes_decode_to_their_modes() {
    use crate::engine::curve_extrapolation_from_u8;
    let modes = [
        CurveExtrapolation::Clamp,
        CurveExtrapolation::Loop,
        CurveExtrapolation::PingPong,
        CurveExtrapolation::LoopWithOffset,
        CurveExtrapolation::Linear,
    ];
    for mode in modes {
        assert_eq!(curve_extrapolation_from_u8(mode as u8), Some(mode));
    }
    assert_eq!(curve_extrapolation_from_u8(5), None);
}
