use super::*;
use std::f32::consts::FRAC_PI_2;

#[test]
fn vec3_round_trip() {
    let v = Vec3::new(1.0, 2.0, 3.0);
    let rapier_v = vec3_to_rapier(v);
    let back = vec3_from_rapier(rapier_v);
    assert!((v - back).length() < 1e-6);
}

#[test]
fn quat_identity_round_trip() {
    let q = Quat::IDENTITY;
    let pose = isometry_to_rapier(Vec3::ZERO, q);
    let (_, back) = isometry_from_rapier(&pose);
    assert!((q - back).length() < 1e-6);
}

#[test]
fn isometry_round_trip() {
    let pos = Vec3::new(10.0, -5.0, 3.0);
    let rot = Quat::from_rotation_z(1.0).normalize();
    let pose = isometry_to_rapier(pos, rot);
    let (back_pos, back_rot) = isometry_from_rapier(&pose);
    assert!((pos - back_pos).length() < 1e-5);
    assert!((rot - back_rot).length() < 1e-5);
}

#[test]
fn vec3_zero() {
    let v = Vec3::ZERO;
    let rapier_v = vec3_to_rapier(v);
    let back = vec3_from_rapier(rapier_v);
    assert_eq!(back, Vec3::ZERO);
}

#[test]
fn quat_round_trip() {
    let q = Quat::from_rotation_y(FRAC_PI_2);
    let pose = isometry_to_rapier(Vec3::ZERO, q);
    let (_, back) = isometry_from_rapier(&pose);
    assert!((q - back).length() < 1e-5);
}
