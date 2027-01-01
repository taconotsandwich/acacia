use crate::leaves::tests::{read, written};
use acacia_binary::Value;
use acacia_core::{Color, Color32, Matrix4x4, Quaternion, RangeInt, Rect, RectInt, Vector3, Vector3Int};
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

fn floats(values: &[f64]) -> Value {
    Value::Array(values.iter().copied().map(Value::Float).collect())
}

fn integers(values: &[i64]) -> Value {
    Value::Array(values.iter().copied().map(Value::Integer).collect())
}

#[test]
fn a_matrix_writes_the_managed_row_order() {
    let matrix =
        Matrix4x4::create_scale(Vector3::splat(2.0)) * Matrix4x4::create_translation(Vector3::new(1.0, 2.0, 3.0));
    let expected = floats(&[
        2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 1.0, 2.0, 3.0, 1.0,
    ]);
    assert_eq!(written(matrix), Ok(expected.clone()));
    assert_eq!(read::<Matrix4x4>(&expected), Ok(matrix));
    let short: Vec<Value> = vec![Value::Float(1.0); 15];
    assert_eq!(
        read::<Matrix4x4>(&Value::Array(short)).expect_err("short").to_string(),
        "ToMatrix4x4 expected 16 elements, got 15."
    );
}

#[test]
fn rotations_normalise_and_zero_writes_identity() {
    assert_eq!(
        written(Quaternion::new(0.0, 0.0, 0.0, 0.0)),
        Ok(floats(&[0.0, 0.0, 0.0, 1.0]))
    );
    let read_ident = read::<Quaternion>(&integers(&[0, 0, 0, 2])).expect("reads");
    assert_eq!(read_ident, Quaternion::IDENTITY);
    let non_unit = read::<Quaternion>(&integers(&[0, 2, 0, 2])).expect("reads non-unit");
    let expected = Quaternion::new(0.0, 2.0, 0.0, 2.0).normalize();
    assert!((non_unit - expected).length() < 1e-6);
    assert_eq!(
        super::read_rotation(&integers(&[0, 0, 0, 0]))
            .expect_err("zero")
            .to_string(),
        "'ToQuaternion' must be a non-zero quaternion with a finite length."
    );
    assert_eq!(
        written(Quaternion::new(1e-4, 0.0, 0.0, 0.0))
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
    assert_eq!(read::<Color32>(&integers(&[9, 8, 7])), Ok(Color32::new(9, 8, 7, 255)));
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
        read::<Vector3Int>(&integers(&[1, max + 1, 3]))
            .expect_err("wide")
            .to_string(),
        "Array item y must be an integer in Int32 range."
    );
}
