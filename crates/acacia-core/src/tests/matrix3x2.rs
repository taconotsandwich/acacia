use core::f32::consts::FRAC_PI_2;

use crate::{Matrix3x2, Vector2};

#[test]
fn a_product_applies_the_left_side_first() {
    let scale = Matrix3x2::create_scale(Vector2::splat(2.0));
    let movement = Matrix3x2::create_translation(Vector2::new(1.0, 0.0));
    assert_eq!(Vector2::ONE.transform(scale * movement), Vector2::new(3.0, 2.0));
    assert_eq!(Vector2::ONE.transform(movement * scale), Vector2::new(4.0, 2.0));
}

#[test]
fn a_rotation_turns_counterclockwise() {
    let turned = Vector2::UNIT_X.transform(Matrix3x2::create_rotation(FRAC_PI_2));
    assert!(turned.distance(Vector2::UNIT_Y) < 1e-6, "{turned:?}");
}

#[test]
fn an_inverse_undoes_the_matrix_and_a_flat_one_has_none() {
    let matrix = Matrix3x2::create_scale(Vector2::new(2.0, 3.0))
        * Matrix3x2::create_rotation(0.7)
        * Matrix3x2::create_translation(Vector2::new(5.0, 6.0));
    assert!((matrix.get_determinant() - 6.0).abs() < 1e-5);
    let inverse = matrix.invert().expect("the matrix keeps area");
    let point = Vector2::new(1.5, -2.5);
    assert!(point.transform(matrix).transform(inverse).distance(point) < 1e-5);
    assert_eq!(Matrix3x2::create_scale(Vector2::new(1.0, 0.0)).invert(), None);
    assert_eq!(Matrix3x2::create_scale(Vector2::splat(f32::NAN)).invert(), None);
}

#[test]
fn identity_is_the_default_and_finite() {
    assert!(Matrix3x2::default().is_identity());
    assert!(!Matrix3x2::create_rotation(0.1).is_identity());
    assert!(Matrix3x2::IDENTITY.is_finite());
    assert!(!Matrix3x2::create_translation(Vector2::new(f32::NAN, 0.0)).is_finite());
}
