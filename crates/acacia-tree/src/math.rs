//! Vectors, rotations, matrices, colours and rectangles as arrays, with the managed
//! encodings and reader names: a `Vector3` is `[x, y, z]`, a `Matrix4x4` 16 floats row by
//! row, a `Quaternion` `[x, y, z, w]` normalised on read in the managed operation order.

use crate::error::TreeError;
use crate::leaves::leaf_codec;
use crate::text::round_trip_single;
use crate::values::{
    byte_item, int32s, integers_value, out_of_range, require_array_between, singles, singles_value, to_finite_single,
};
use acacia_binary::Value;
use acacia_core::{
    Color, Color32, Matrix4x4, Quaternion, RangeInt, Rect, RectInt, Vector2, Vector2Int, Vector3, Vector3Int, Vector4,
};
use alloc::format;
use alloc::string::String;

const MATRIX_LABELS: [&str; 16] = [
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15",
];

leaf_codec!(Vector2, |value| singles_value(&value.to_array()), |tree| {
    singles(tree, "ToVector2", ["x", "y"]).map(Vector2::from_array)
});

leaf_codec!(Vector3, |value| singles_value(&value.to_array()), |tree| {
    singles(tree, "ToVector3", ["x", "y", "z"]).map(Vector3::from_array)
});

leaf_codec!(Vector4, |value| singles_value(&value.to_array()), |tree| {
    singles(tree, "ToVector4", ["x", "y", "z", "w"]).map(Vector4::from_array)
});

leaf_codec!(Quaternion, |value| write_rotation(*value), |tree| read_rotation(tree));

leaf_codec!(Matrix4x4, |value| singles_value(&value.to_array()), |tree| singles(
    tree,
    "ToMatrix4x4",
    MATRIX_LABELS
)
.map(Matrix4x4::from_array));

leaf_codec!(
    Vector2Int,
    |value| Ok(integers_value(&[i64::from(value.x), i64::from(value.y)])),
    |tree| int32s(tree, "ToVector2Int", ["x", "y"]).map(Vector2Int::from_array)
);

leaf_codec!(
    Vector3Int,
    |value| Ok(integers_value(&[
        i64::from(value.x),
        i64::from(value.y),
        i64::from(value.z)
    ])),
    |tree| int32s(tree, "ToVector3Int", ["x", "y", "z"]).map(Vector3Int::from_array)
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
fn write_rotation(value: Quaternion) -> Result<Value, TreeError> {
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

fn read_rotation(tree: &Value) -> Result<Quaternion, TreeError> {
    let components = singles(tree, "ToQuaternion", ["x", "y", "z", "w"])?;
    if !holds_rotation(components) {
        return Err(TreeError::new(
            "'ToQuaternion' must be a non-zero quaternion with a finite length.",
        ));
    }
    let length = libm::sqrtf(length_squared(components));
    let [x, y, z, w] = components;
    Ok(Quaternion::new(x / length, y / length, z / length, w / length))
}

leaf_codec!(
    Color,
    |value| singles_value(&[value.r(), value.g(), value.b(), value.a()]),
    |tree| read_color(tree)
);

fn read_color(tree: &Value) -> Result<Color, TreeError> {
    let items = require_array_between(tree, 3, 4, "ToColor")?;
    let r = to_finite_single(&items[0], "r")?;
    let g = to_finite_single(&items[1], "g")?;
    let b = to_finite_single(&items[2], "b")?;
    let a = match items.get(3) {
        Some(alpha) => to_finite_single(alpha, "a")?,
        None => 1.0,
    };
    for (channel, name) in [(r, "r"), (g, "g"), (b, "b"), (a, "a")] {
        if !(0.0..=1.0).contains(&channel) {
            return Err(out_of_range(
                "ToColor",
                &format!("{name} must be finite and in [0, 1]."),
                name,
                &round_trip_single(channel),
            ));
        }
    }
    Ok(Color::new(r, g, b, a))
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
    |value| singles_value(&[value.x(), value.y(), value.width(), value.height()]),
    |tree| {
        let [x, y, width, height] = singles(tree, "ToRect", ["x", "y", "width", "height"])?;
        Ok(Rect::new(x, y, width, height))
    }
);

/// What the managed `RectInt` constructor rejects when [`RectInt::try_new`] fails.
fn rect_int_problem(position: Vector2Int, size: Vector2Int) -> String {
    if size.x < 0 || size.y < 0 {
        String::from("Size components must not be negative.")
    } else {
        format!("{} + size overflows int.", vector2_int_text(position))
    }
}

fn vector2_int_text(value: Vector2Int) -> String {
    format!("Vector2Int({}, {})", value.x, value.y)
}

leaf_codec!(
    RectInt,
    |value| Ok(integers_value(&[
        i64::from(value.position().x),
        i64::from(value.position().y),
        i64::from(value.size().x),
        i64::from(value.size().y),
    ])),
    |tree| {
        let [x, y, width, height] = int32s(tree, "ToRectInt", ["x", "y", "width", "height"])?;
        let position = Vector2Int::new(x, y);
        let size = Vector2Int::new(width, height);
        match RectInt::try_new(position, size) {
            Some(rect) => Ok(rect),
            None => Err(out_of_range(
                "ToRectInt",
                &rect_int_problem(position, size),
                "size",
                &vector2_int_text(size),
            )),
        }
    }
);

leaf_codec!(
    RangeInt,
    |value| Ok(integers_value(&[i64::from(value.start), i64::from(value.length)])),
    |tree| {
        let [start, length] = int32s(tree, "ToRangeInt", ["start", "length"])?;
        Ok(RangeInt::new(start, length))
    }
);

#[cfg(test)]
#[path = "tests/math.rs"]
mod tests;
