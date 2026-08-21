use super::*;
use std::f32::consts::PI;

#[test]
fn f32_lerp_midpoint() {
    let v = f32::lerp_value(&0.0, &10.0, 0.5);
    assert!((v - 5.0).abs() < 1e-6);
}

#[test]
fn f32_lerp_endpoints_exact() {
    assert_eq!(f32::lerp_value(&-3.0, &7.0, 0.0), -3.0);
    assert_eq!(f32::lerp_value(&-3.0, &7.0, 1.0), 7.0);
}

#[test]
fn f32_extrapolate_one_step() {
    // prev=0, curr=2, step=2 -> at t=1 -> 4.
    let v = f32::extrapolate_value(&0.0, &2.0, 1.0);
    assert!((v - 4.0).abs() < 1e-6);
}

#[test]
fn vec3_lerp_midpoint() {
    let a = Vec3::new(0.0, 0.0, 0.0);
    let b = Vec3::new(10.0, 0.0, -4.0);
    let v = Vec3::lerp_value(&a, &b, 0.5);
    assert!((v - Vec3::new(5.0, 0.0, -2.0)).length() < 1e-5);
}

#[test]
fn quat_slerp_half_pi() {
    // Endpoints exactly 180° apart: slerp direction is ambiguous
    // because the dot product is zero (or near zero due to fp
    // rounding in `from_rotation_y(PI)`). Either +PI/2 or -PI/2
    // is a valid midpoint of the 180° arc; we accept both. The
    // important invariant is that the result is *some* 90°
    // rotation around the y axis.
    let a = Quat::from_rotation_y(0.0);
    let b = Quat::from_rotation_y(PI);
    let mid = Quat::lerp_value(&a, &b, 0.5);
    let plus = Quat::from_rotation_y(PI / 2.0);
    let minus = Quat::from_rotation_y(-PI / 2.0);
    // Quaternions q and -q represent the same rotation; compare
    // |dot| > 0.999 (i.e. within ~2.5° in either direction).
    let d_plus = mid.dot(plus).abs();
    let d_minus = mid.dot(minus).abs();
    assert!(
        d_plus > 0.999 || d_minus > 0.999,
        "mid={mid:?}, neither +PI/2 nor -PI/2; |dot| = ({d_plus}, {d_minus})"
    );
}

#[test]
fn quat_slerp_unambiguous_quarter_arc() {
    // A non-antipodal pair where the short arc is well-defined.
    // From identity to PI/2, midpoint is PI/4.
    let a = Quat::from_rotation_y(0.0);
    let b = Quat::from_rotation_y(PI / 2.0);
    let mid = Quat::lerp_value(&a, &b, 0.5);
    let expected = Quat::from_rotation_y(PI / 4.0);
    let dot = mid.dot(expected).abs();
    assert!(dot > 0.999, "dot={dot}, mid={mid:?}, expected={expected:?}");
}
