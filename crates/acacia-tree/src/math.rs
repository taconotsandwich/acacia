//! Vectors, rotations, matrices, colours and rectangles as arrays, with the managed
//! encodings and reader names: `Vec3` is `[x, y, z]`, a `Mat4` 16 floats in the managed
//! row-by-row order (glam's column order, the same memory), a `Quat` `[x, y, z, w]`
//! normalised on read in the managed operation order.

use crate::error::TreeError;
use crate::leaves::leaf_codec;
use crate::text::round_trip_single;
use crate::values::{
    byte_item, int32s, integers_value, out_of_range, require_array_between, singles, singles_value,
    to_finite_single,
};
use acacia_binary::Value;
use alloc::format;
use alloc::string::String;
use glam::{IVec2, IVec3, Mat4, Quat, Vec2, Vec3, Vec4};

/// A colour with channels in `0..=1`; a channel outside that range has no stored form.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }
}

/// A colour with byte channels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Color32 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color32 {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
}

/// A rectangle by its corner and size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// A cell rectangle by its min cell and size. The size is not negative and
/// `position + size` fits `i32`, or the rectangle has no stored form.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct RectInt {
    pub position: IVec2,
    pub size: IVec2,
}

impl RectInt {
    pub const fn new(position: IVec2, size: IVec2) -> Self {
        Self { position, size }
    }
}

/// A run of `length` indices from `start`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct RangeInt {
    pub start: i32,
    pub length: i32,
}

impl RangeInt {
    pub const fn new(start: i32, length: i32) -> Self {
        Self { start, length }
    }
}

const MATRIX_LABELS: [&str; 16] = [
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15",
];

leaf_codec!(Vec2, |value| singles_value(&value.to_array()), |tree| {
    singles(tree, "ToVector2", ["x", "y"]).map(Vec2::from_array)
});

leaf_codec!(Vec3, |value| singles_value(&value.to_array()), |tree| {
    singles(tree, "ToVector3", ["x", "y", "z"]).map(Vec3::from_array)
});

leaf_codec!(Vec4, |value| singles_value(&value.to_array()), |tree| {
    singles(tree, "ToVector4", ["x", "y", "z", "w"]).map(Vec4::from_array)
});

leaf_codec!(Quat, |value| write_rotation(*value), |tree| read_rotation(
    tree
));

leaf_codec!(
    Mat4,
    |value| singles_value(&value.to_cols_array()),
    |tree| singles(tree, "ToMatrix4x4", MATRIX_LABELS).map(|items| Mat4::from_cols_array(&items))
);

leaf_codec!(
    IVec2,
    |value| Ok(integers_value(&[i64::from(value.x), i64::from(value.y)])),
    |tree| int32s(tree, "ToVector2Int", ["x", "y"]).map(IVec2::from_array)
);

leaf_codec!(
    IVec3,
    |value| Ok(integers_value(&[
        i64::from(value.x),
        i64::from(value.y),
        i64::from(value.z)
    ])),
    |tree| int32s(tree, "ToVector3Int", ["x", "y", "z"]).map(IVec3::from_array)
);

/// The squared length as the managed vector dot product sums it: pairwise.
fn length_squared([x, y, z, w]: [f32; 4]) -> f32 {
    (x * x + y * y) + (z * z + w * w)
}

/// Whether a quaternion can be normalised: the bound is `f32::EPSILON`, the importer's.
fn holds_rotation(components: [f32; 4]) -> bool {
    let length_squared = length_squared(components);
    length_squared.is_finite() && length_squared > f32::EPSILON
}

/// The all-zero quaternion, an unset rotation, is written as identity.
fn write_rotation(value: Quat) -> Result<Value, TreeError> {
    let components = value.to_array();
    if components == [0.0; 4] {
        singles_value(&[0.0, 0.0, 0.0, 1.0])
    } else if holds_rotation(components) {
        singles_value(&components)
    } else {
        Err(TreeError::new(
            "a rotation must be a non-zero quaternion with a finite length.",
        ))
    }
}

fn read_rotation(tree: &Value) -> Result<Quat, TreeError> {
    let components = singles(tree, "ToQuaternion", ["x", "y", "z", "w"])?;
    if !holds_rotation(components) {
        return Err(TreeError::new(
            "'ToQuaternion' must be a non-zero quaternion with a finite length.",
        ));
    }
    let length = libm::sqrtf(length_squared(components));
    let [x, y, z, w] = components;
    Ok(Quat::from_xyzw(
        x / length,
        y / length,
        z / length,
        w / length,
    ))
}

fn unit_interval(value: f32) -> bool {
    value.is_finite() && (0.0..=1.0).contains(&value)
}

fn channels(value: &Color) -> [(f32, &'static str); 4] {
    [
        (value.r, "r"),
        (value.g, "g"),
        (value.b, "b"),
        (value.a, "a"),
    ]
}

leaf_codec!(Color, |value| write_color(value), |tree| read_color(tree));

fn write_color(value: &Color) -> Result<Value, TreeError> {
    if let Some((_, name)) = channels(value)
        .into_iter()
        .find(|(channel, _)| !unit_interval(*channel))
    {
        return Err(TreeError::new(format!(
            "{name} must be finite and in [0, 1]."
        )));
    }
    singles_value(&[value.r, value.g, value.b, value.a])
}

fn read_color(tree: &Value) -> Result<Color, TreeError> {
    let items = require_array_between(tree, 3, 4, "ToColor")?;
    let color = Color {
        r: to_finite_single(&items[0], "r")?,
        g: to_finite_single(&items[1], "g")?,
        b: to_finite_single(&items[2], "b")?,
        a: match items.get(3) {
            Some(alpha) => to_finite_single(alpha, "a")?,
            None => 1.0,
        },
    };
    match channels(&color)
        .into_iter()
        .find(|(channel, _)| !unit_interval(*channel))
    {
        Some((channel, name)) => Err(out_of_range(
            "ToColor",
            &format!("{name} must be finite and in [0, 1]."),
            name,
            &round_trip_single(channel),
        )),
        None => Ok(color),
    }
}

leaf_codec!(
    Color32,
    |value| Ok(integers_value(&[
        i64::from(value.r),
        i64::from(value.g),
        i64::from(value.b),
        i64::from(value.a)
    ])),
    |tree| {
        let items = require_array_between(tree, 3, 4, "ToColor32")?;
        Ok(Color32 {
            r: byte_item(&items[0], "r")?,
            g: byte_item(&items[1], "g")?,
            b: byte_item(&items[2], "b")?,
            a: match items.get(3) {
                Some(alpha) => byte_item(alpha, "a")?,
                None => u8::MAX,
            },
        })
    }
);

leaf_codec!(
    Rect,
    |value| singles_value(&[value.x, value.y, value.width, value.height]),
    |tree| {
        let [x, y, width, height] = singles(tree, "ToRect", ["x", "y", "width", "height"])?;
        Ok(Rect::new(x, y, width, height))
    }
);

/// What the managed `RectInt` constructor rejects, if anything.
fn rect_int_problem(position: IVec2, size: IVec2) -> Option<String> {
    if size.x < 0 || size.y < 0 {
        Some(String::from("Size components must not be negative."))
    } else if i64::from(position.x) + i64::from(size.x) > i64::from(i32::MAX)
        || i64::from(position.y) + i64::from(size.y) > i64::from(i32::MAX)
    {
        Some(format!(
            "{} + size overflows int.",
            vector2_int_text(position)
        ))
    } else {
        None
    }
}

fn vector2_int_text(value: IVec2) -> String {
    format!("Vector2Int({}, {})", value.x, value.y)
}

leaf_codec!(
    RectInt,
    |value| match rect_int_problem(value.position, value.size) {
        Some(problem) => Err(TreeError::new(problem)),
        None => Ok(integers_value(&[
            i64::from(value.position.x),
            i64::from(value.position.y),
            i64::from(value.size.x),
            i64::from(value.size.y),
        ])),
    },
    |tree| {
        let [x, y, width, height] = int32s(tree, "ToRectInt", ["x", "y", "width", "height"])?;
        let rect = RectInt::new(IVec2::new(x, y), IVec2::new(width, height));
        match rect_int_problem(rect.position, rect.size) {
            Some(problem) => Err(out_of_range(
                "ToRectInt",
                &problem,
                "size",
                &vector2_int_text(rect.size),
            )),
            None => Ok(rect),
        }
    }
);

leaf_codec!(
    RangeInt,
    |value| Ok(integers_value(&[
        i64::from(value.start),
        i64::from(value.length)
    ])),
    |tree| {
        let [start, length] = int32s(tree, "ToRangeInt", ["start", "length"])?;
        Ok(RangeInt::new(start, length))
    }
);

#[cfg(test)]
mod tests {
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
}
