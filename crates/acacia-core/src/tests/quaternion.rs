use core::f32::consts::{FRAC_PI_2, PI};

use glam::{EulerRot, Quat};

use crate::engine::{ToGlam, ToScript};
use crate::{Matrix4x4, Quaternion, Vector3};

fn assert_same_turn(actual: Quaternion, expected: Quaternion) {
    assert!(
        actual.dot(expected).abs() > 1.0 - 1e-6,
        "{actual:?} is not {expected:?}"
    );
}

#[test]
fn the_default_is_no_rotation() {
    assert!(Quaternion::default().is_identity());
    assert_eq!(Quaternion::IDENTITY, Quaternion::new(0.0, 0.0, 0.0, 1.0));
    assert!(!Quaternion::new(1.0, 0.0, 0.0, 0.0).is_identity());
}

#[test]
fn yaw_pitch_and_roll_turn_around_y_x_and_z() {
    for (yaw, pitch, roll) in [(0.5, 0.0, 0.0), (0.0, 0.5, 0.0), (0.0, 0.0, 0.5), (0.4, -1.1, 2.3)] {
        let expected = Quat::from_euler(EulerRot::YXZ, yaw, pitch, roll).to_script();
        assert_same_turn(Quaternion::create_from_yaw_pitch_roll(yaw, pitch, roll), expected);
    }
}

#[test]
fn a_product_turns_by_the_right_side_first() {
    let yaw = Quaternion::create_from_axis_angle(Vector3::UNIT_Y, FRAC_PI_2);
    let pitch = Quaternion::create_from_axis_angle(Vector3::UNIT_X, FRAC_PI_2);
    let turned = Vector3::UNIT_Z.transform_by_quaternion(yaw * pitch);
    let in_steps = Vector3::UNIT_Z
        .transform_by_quaternion(pitch)
        .transform_by_quaternion(yaw);
    assert!(turned.distance(in_steps) < 1e-6);
    assert!(turned.distance(-Vector3::UNIT_Y) < 1e-6, "{turned:?}");
}

#[test]
fn an_inverse_undoes_a_turn_of_any_length() {
    let rotation = Quaternion::create_from_yaw_pitch_roll(0.4, -1.1, 2.3);
    assert_same_turn(rotation * rotation.conjugate(), Quaternion::IDENTITY);
    let product = (rotation * 2.0) * (rotation * 2.0).inverse();
    assert!((product - Quaternion::IDENTITY).length() < 1e-6, "{product:?}");
    assert!(((rotation * 3.0).normalize() - rotation).length() < 1e-6);
}

#[test]
fn interpolation_takes_the_short_way_round() {
    let from = Quaternion::IDENTITY;
    let to = Quaternion::create_from_axis_angle(Vector3::UNIT_Z, FRAC_PI_2);
    let half = Quaternion::create_from_axis_angle(Vector3::UNIT_Z, FRAC_PI_2 / 2.0);
    assert_same_turn(from.slerp(to, 0.5), half);
    assert_same_turn(from.slerp(-to, 0.5), half);
    assert_same_turn(from.lerp(to, 0.5), half);
    assert_same_turn(from.lerp(-to, 0.5), half);
    let third = Quaternion::create_from_axis_angle(Vector3::UNIT_Z, FRAC_PI_2 / 3.0);
    assert!((from.slerp(to, 1.0 / 3.0) - third).length() < 1e-6);
    assert!((from.slerp(from, 0.5) - from).length() < 1e-6);
}

#[test]
fn a_rotation_matrix_gives_its_quaternion_back() {
    // One per branch: the trace, then each axis whose diagonal leads.
    let turns = [
        Quaternion::create_from_yaw_pitch_roll(0.4, 0.3, 0.2),
        Quaternion::create_from_axis_angle(Vector3::UNIT_X, PI - 0.1),
        Quaternion::create_from_axis_angle(Vector3::UNIT_Y, PI - 0.1),
        Quaternion::create_from_axis_angle(Vector3::UNIT_Z, PI - 0.1),
        Quaternion::create_from_axis_angle(Vector3::new(1.0, 2.0, 3.0).normalize(), PI - 0.2),
        Quaternion::create_from_axis_angle(Vector3::new(1.0, 3.0, 2.0).normalize(), PI - 0.2),
        Quaternion::create_from_axis_angle(Vector3::new(3.0, 2.0, 1.0).normalize(), PI - 0.2),
    ];
    for turn in turns {
        let back = Quaternion::create_from_rotation_matrix(Matrix4x4::create_from_quaternion(turn));
        assert_same_turn(back, turn);
        assert!((back.length() - 1.0).abs() < 1e-5);
    }
}

#[test]
fn glam_turns_a_vector_the_same_way() {
    let rotation = Quaternion::create_from_yaw_pitch_roll(0.4, -1.1, 2.3);
    let vector = Vector3::new(1.5, -2.0, 0.25);
    let by_glam = (rotation.to_glam() * vector.to_glam()).to_script();
    assert!(vector.transform_by_quaternion(rotation).distance(by_glam) < 1e-6);
}
