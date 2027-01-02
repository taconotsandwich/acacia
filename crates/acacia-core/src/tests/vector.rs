use alloc::format;
use alloc::string::ToString;

use crate::{Matrix3x2, Matrix4x4, Quaternion, Vector2, Vector3, Vector4};

#[test]
fn a_vector_is_its_components_in_memory_order() {
    assert_eq!(size_of::<Vector2>(), 8);
    assert_eq!(size_of::<Vector3>(), 12);
    assert_eq!(size_of::<Vector4>(), 16);
    assert_eq!(Vector3::from_array([1.0, 2.0, 3.0]), Vector3::new(1.0, 2.0, 3.0));
    assert_eq!(<[f32; 4]>::from(Vector4::new(1.0, 2.0, 3.0, 4.0)), [1.0, 2.0, 3.0, 4.0]);
    assert_eq!(Vector2::from([1.0, 2.0]), Vector2::new(1.0, 2.0));
    assert_eq!(
        Vector3::from_xy(Vector2::new(1.0, 2.0), 3.0),
        Vector3::new(1.0, 2.0, 3.0)
    );
    assert_eq!(Vector3::new(1.0, 2.0, 3.0).as_vector2(), Vector2::new(1.0, 2.0));
    assert_eq!(
        Vector4::from_xyz(Vector3::new(1.0, 2.0, 3.0), 4.0),
        Vector4::new(1.0, 2.0, 3.0, 4.0)
    );
    assert_eq!(
        Vector4::new(1.0, 2.0, 3.0, 4.0).as_vector3(),
        Vector3::new(1.0, 2.0, 3.0)
    );
}

#[test]
fn operators_work_component_by_component() {
    let a = Vector3::new(1.0, 2.0, 3.0);
    let b = Vector3::new(4.0, 8.0, -6.0);
    assert_eq!(a + b, Vector3::new(5.0, 10.0, -3.0));
    assert_eq!(a - b, Vector3::new(-3.0, -6.0, 9.0));
    assert_eq!(a * b, Vector3::new(4.0, 16.0, -18.0));
    assert_eq!(b / a, Vector3::new(4.0, 4.0, -2.0));
    assert_eq!(a * 2.0, Vector3::new(2.0, 4.0, 6.0));
    assert_eq!(2.0 * a, a * 2.0);
    assert_eq!(a / 2.0, Vector3::new(0.5, 1.0, 1.5));
    assert_eq!(-a, Vector3::new(-1.0, -2.0, -3.0));
    let mut c = a;
    c += b;
    c -= a;
    c *= 0.5;
    c *= Vector3::new(2.0, 2.0, 2.0);
    c /= 2.0;
    c /= Vector3::splat(0.5);
    assert_eq!(c, b);
}

#[test]
fn lengths_distances_and_products() {
    let v = Vector2::new(3.0, 4.0);
    assert_eq!(v.length(), 5.0);
    assert_eq!(v.length_squared(), 25.0);
    assert_eq!(v.normalize(), Vector2::new(0.6, 0.8));
    assert!(!Vector2::ZERO.normalize().is_finite());
    assert_eq!(v.distance(Vector2::ZERO), 5.0);
    assert_eq!(v.distance_squared(Vector2::new(3.0, 1.0)), 9.0);
    assert_eq!(
        Vector4::new(1.0, 2.0, 3.0, 4.0).dot(Vector4::new(5.0, 6.0, 7.0, 8.0)),
        70.0
    );
    assert_eq!(Vector3::UNIT_X.cross(Vector3::UNIT_Y), Vector3::UNIT_Z);
    assert_eq!(Vector2::UNIT_X.cross(Vector2::UNIT_Y), 1.0);
    assert_eq!(Vector2::UNIT_Y.cross(Vector2::UNIT_X), -1.0);
}

#[test]
fn componentwise_choices_and_interpolation() {
    let a = Vector2::new(-1.0, 5.0);
    let b = Vector2::new(2.0, 3.0);
    assert_eq!(a.min(b), Vector2::new(-1.0, 3.0));
    assert_eq!(a.max(b), Vector2::new(2.0, 5.0));
    assert_eq!(a.abs(), Vector2::new(1.0, 5.0));
    assert_eq!(a.clamp(Vector2::ZERO, Vector2::ONE), Vector2::new(0.0, 1.0));
    assert_eq!(Vector2::new(4.0, 9.0).square_root(), Vector2::new(2.0, 3.0));
    assert_eq!(a.lerp(b, 0.5), Vector2::new(0.5, 4.0));
    assert_eq!(a.lerp(b, 2.0), Vector2::new(5.0, 1.0));
    assert_eq!(Vector2::new(1.0, -1.0).reflect(Vector2::UNIT_Y), Vector2::ONE);
    assert_eq!(
        Vector3::new(1.0, -1.0, 2.0).reflect(Vector3::UNIT_Y),
        Vector3::new(1.0, 1.0, 2.0)
    );
}

#[test]
fn a_component_that_is_not_finite_makes_the_vector_not_finite() {
    assert!(Vector3::ONE.is_finite());
    assert!(!Vector3::new(0.0, f32::NAN, 0.0).is_finite());
    assert!(!Vector2::new(0.0, f32::INFINITY).is_finite());
    assert!(!Vector4::new(f32::NEG_INFINITY, 0.0, 0.0, 0.0).is_finite());
}

#[test]
fn points_take_the_translation_and_directions_do_not() {
    let matrix = Matrix4x4::create_scale(Vector3::splat(2.0)) * Matrix4x4::create_translation(Vector3::UNIT_X);
    assert_eq!(Vector3::ONE.transform(matrix), Vector3::new(3.0, 2.0, 2.0));
    assert_eq!(Vector3::ONE.transform_normal(matrix), Vector3::splat(2.0));
    assert_eq!(
        Vector4::new(1.0, 1.0, 1.0, 1.0) * matrix,
        Vector4::new(3.0, 2.0, 2.0, 1.0)
    );
    assert_eq!(
        Vector4::new(1.0, 1.0, 1.0, 0.0) * matrix,
        Vector4::new(2.0, 2.0, 2.0, 0.0)
    );

    let matrix = Matrix3x2::create_scale(Vector2::splat(2.0)) * Matrix3x2::create_translation(Vector2::UNIT_Y);
    assert_eq!(Vector2::ONE.transform(matrix), Vector2::new(2.0, 3.0));
    assert_eq!(Vector2::ONE.transform_normal(matrix), Vector2::splat(2.0));
}

#[test]
fn a_quaternion_turns_a_vector_as_its_matrix_does() {
    let rotation = Quaternion::create_from_yaw_pitch_roll(0.4, -1.1, 2.3);
    let vector = Vector3::new(1.5, -2.0, 0.25);
    let turned = vector.transform_by_quaternion(rotation);
    let by_matrix = vector.transform(Matrix4x4::create_from_quaternion(rotation));
    assert!(turned.distance(by_matrix) < 1e-6, "{turned:?} {by_matrix:?}");
}

#[test]
fn a_vector_prints_its_components() {
    assert_eq!(Vector2::new(1.0, -2.5).to_string(), "<1, -2.5>");
    assert_eq!(format!("{:.2}", Vector3::new(1.0, 2.0, 0.125)), "<1.00, 2.00, 0.12>");
}
