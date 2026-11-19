use super::{Color, Color32, RangeInt, Rect, RectInt};
use crate::leaves::tests::{read, written};
use acacia_binary::Value;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;
use glam::{IVec2, IVec3, Mat4, Quat, Vec3};

fn floats(values: &[f64]) -> Value {
    Value::Array(values.iter().copied().map(Value::Float).collect())
}

fn integers(values: &[i64]) -> Value {
    Value::Array(values.iter().copied().map(Value::Integer).collect())
}

#[test]
fn a_matrix_writes_the_managed_row_order() {
    let matrix =
        Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0)) * Mat4::from_scale(Vec3::splat(2.0));
    let expected = floats(&[
        2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 1.0, 2.0, 3.0, 1.0,
    ]);
    assert_eq!(written(matrix), Ok(expected.clone()));
    assert_eq!(read::<Mat4>(&expected), Ok(matrix));
    let short: Vec<Value> = vec![Value::Float(1.0); 15];
    assert_eq!(
        read::<Mat4>(&Value::Array(short))
            .expect_err("short")
            .to_string(),
        "ToMatrix4x4 expected 16 elements, got 15."
    );
}

#[test]
fn rotations_normalise_and_zero_writes_identity() {
    assert_eq!(
        written(Quat::from_xyzw(0.0, 0.0, 0.0, 0.0)),
        Ok(floats(&[0.0, 0.0, 0.0, 1.0]))
    );
    let read = read::<Quat>(&integers(&[0, 0, 0, 2])).expect("reads");
    assert_eq!(read, Quat::IDENTITY);
    assert_eq!(
        super::read_rotation(&integers(&[0, 0, 0, 0]))
            .expect_err("zero")
            .to_string(),
        "'ToQuaternion' must be a non-zero quaternion with a finite length."
    );
    assert_eq!(
        written(Quat::from_xyzw(1e-4, 0.0, 0.0, 0.0))
            .expect_err("tiny")
            .to_string(),
        "a rotation must be a non-zero quaternion with a finite length."
    );
}

#[test]
fn colours_keep_their_channel_range() {
    assert_eq!(
        read::<Color>(&floats(&[0.25, 0.5, 0.75])),
        Ok(Color::new(0.25, 0.5, 0.75, 1.0))
    );
    assert_eq!(
        read::<Color>(&floats(&[0.25, 1.5, 0.75]))
            .expect_err("range")
            .to_string(),
        "ToColor: g must be finite and in [0, 1]. (Parameter 'g')\nActual value was 1.5."
    );
    assert_eq!(
        written(Color::new(0.0, 0.0, -1.0, 1.0))
            .expect_err("range")
            .to_string(),
        "b must be finite and in [0, 1]."
    );
    assert_eq!(
        read::<Color32>(&integers(&[9, 8, 7])),
        Ok(Color32::new(9, 8, 7, 255))
    );
}

#[test]
fn rectangles_and_ranges_are_arrays() {
    assert_eq!(
        written(Rect::new(-1.0, -2.0, 5.0, 6.0)),
        Ok(floats(&[-1.0, -2.0, 5.0, 6.0]))
    );
    assert_eq!(written(RangeInt::new(5, 6)), Ok(integers(&[5, 6])));
    assert_eq!(
        read::<RectInt>(&integers(&[1, 2, -3, 4]))
            .expect_err("negative")
            .to_string(),
        "ToRectInt: Size components must not be negative. (Parameter 'size')\nActual value was Vector2Int(-3, 4)."
    );
    let max = i64::from(i32::MAX);
    assert_eq!(
        read::<RectInt>(&integers(&[max, 0, 1, 0]))
            .expect_err("overflow")
            .to_string(),
        alloc::format!(
            "ToRectInt: Vector2Int({max}, 0) + size overflows int. (Parameter 'size')\nActual value was Vector2Int(1, 0)."
        )
    );
    assert_eq!(
        written(RectInt::new(IVec2::new(0, i32::MAX), IVec2::new(0, 1)))
            .expect_err("overflow")
            .to_string(),
        alloc::format!("Vector2Int(0, {}) + size overflows int.", i32::MAX)
    );
    assert_eq!(
        read::<IVec3>(&integers(&[1, max + 1, 3]))
            .expect_err("wide")
            .to_string(),
        "Array item y must be an integer in Int32 range."
    );
}
