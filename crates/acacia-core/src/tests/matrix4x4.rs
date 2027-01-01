use core::f32::consts::FRAC_PI_2;

use crate::{Matrix3x2, Matrix4x4, Quaternion, Vector2, Vector3};

fn assert_close(actual: Matrix4x4, expected: Matrix4x4) {
    for (a, b) in actual.to_array().into_iter().zip(expected.to_array()) {
        assert!((a - b).abs() < 1e-5, "{actual:?} is not {expected:?}");
    }
}

#[test]
fn a_product_applies_the_left_side_first() {
    let scale = Matrix4x4::create_scale(Vector3::splat(2.0));
    let movement = Matrix4x4::create_translation(Vector3::new(1.0, 0.0, 0.0));
    assert_eq!(Vector3::ONE.transform(scale * movement), Vector3::new(3.0, 2.0, 2.0));
    assert_eq!(Vector3::ONE.transform(movement * scale), Vector3::new(4.0, 2.0, 2.0));
    assert_eq!((scale * movement).translation(), Vector3::new(1.0, 0.0, 0.0));
}

#[test]
fn the_translation_is_the_fourth_row() {
    let matrix = Matrix4x4::create_translation(Vector3::new(5.0, 6.0, 7.0));
    assert_eq!([matrix.m41, matrix.m42, matrix.m43, matrix.m44], [5.0, 6.0, 7.0, 1.0]);
    assert_eq!(&matrix.to_array()[12..], [5.0, 6.0, 7.0, 1.0]);
    let transposed = matrix.transpose();
    assert_eq!([transposed.m14, transposed.m24, transposed.m34], [5.0, 6.0, 7.0]);
    assert_eq!(transposed.transpose(), matrix);
}

#[test]
fn rotations_turn_counterclockwise_around_their_axis() {
    let turns = [
        (
            Matrix4x4::create_rotation_x(FRAC_PI_2),
            Vector3::UNIT_Y,
            Vector3::UNIT_Z,
        ),
        (
            Matrix4x4::create_rotation_y(FRAC_PI_2),
            Vector3::UNIT_Z,
            Vector3::UNIT_X,
        ),
        (
            Matrix4x4::create_rotation_z(FRAC_PI_2),
            Vector3::UNIT_X,
            Vector3::UNIT_Y,
        ),
    ];
    for (matrix, from, to) in turns {
        assert!(from.transform(matrix).distance(to) < 1e-6, "{matrix:?}");
    }
    let angles = Matrix4x4::create_from_yaw_pitch_roll(0.4, -1.1, 2.3);
    assert_close(
        angles,
        Matrix4x4::create_rotation_z(2.3) * Matrix4x4::create_rotation_x(-1.1) * Matrix4x4::create_rotation_y(0.4),
    );
}

#[test]
fn a_matrix_comes_apart_into_scale_rotation_and_translation() {
    let scale = Vector3::new(2.0, 3.0, 4.0);
    let rotation = Quaternion::create_from_yaw_pitch_roll(0.4, -1.1, 2.3);
    let translation = Vector3::new(5.0, 6.0, 7.0);
    let matrix = Matrix4x4::create_scale(scale)
        * Matrix4x4::create_from_quaternion(rotation)
        * Matrix4x4::create_translation(translation);
    let (found_scale, found_rotation, found_translation) = matrix.decompose().expect("the matrix keeps volume");
    assert!(found_scale.distance(scale) < 1e-5);
    assert!(found_rotation.dot(rotation).abs() > 1.0 - 1e-6);
    assert!(found_translation.distance(translation) < 1e-5);
    assert_eq!(Matrix4x4::create_scale(Vector3::new(1.0, 0.0, 1.0)).decompose(), None);
}

#[test]
fn an_inverse_undoes_the_matrix_and_a_flat_one_has_none() {
    let matrix = Matrix4x4::create_scale(Vector3::new(2.0, 3.0, 4.0))
        * Matrix4x4::create_rotation_y(0.7)
        * Matrix4x4::create_translation(Vector3::new(5.0, 6.0, 7.0));
    assert!((matrix.get_determinant() - 24.0).abs() < 1e-4);
    let inverse = matrix.invert().expect("the matrix keeps volume");
    assert_close(matrix * inverse, Matrix4x4::IDENTITY);
    assert_eq!(Matrix4x4::create_scale(Vector3::new(1.0, 0.0, 1.0)).invert(), None);
    assert_eq!(Matrix4x4::create_scale(Vector3::splat(f32::NAN)).invert(), None);
}

#[test]
fn identity_is_the_default_and_finite() {
    assert!(Matrix4x4::default().is_identity());
    assert!(!Matrix4x4::create_scale(Vector3::splat(2.0)).is_identity());
    assert!(Matrix4x4::IDENTITY.is_finite());
    assert!(!Matrix4x4::create_translation(Vector3::new(0.0, f32::INFINITY, 0.0)).is_finite());
}

#[test]
fn a_2d_matrix_moves_the_xy_plane_and_leaves_z_alone() {
    let flat = Matrix3x2::create_rotation(0.5) * Matrix3x2::create_translation(Vector2::new(3.0, 4.0));
    let point = Vector2::new(1.0, 2.0);
    let moved = Vector3::from_xy(point, 9.0).transform(Matrix4x4::from(flat));
    assert!(moved.as_vector2().distance(point.transform(flat)) < 1e-6);
    assert_eq!(moved.z, 9.0);
}
