use super::*;

#[test]
fn angle_between_identical_quats_is_zero() {
    let q = Quat::from_rotation_y(0.5);
    assert!(angle_between(q, q).abs() < 1e-5);
}

#[test]
fn angle_between_opposite_yaw_is_pi() {
    let a = Quat::IDENTITY;
    let b = Quat::from_rotation_y(std::f32::consts::PI);
    let angle = angle_between(a, b);
    assert!((angle - std::f32::consts::PI).abs() < 1e-4);
}
