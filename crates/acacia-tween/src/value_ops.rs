use acacia_core::{Color, Quaternion, Vector2, Vector3, Vector4};
use acacia_value::{Value, ValueShape};

pub(crate) fn is_tween_shape(shape: ValueShape) -> bool {
    matches!(
        shape,
        ValueShape::Float
            | ValueShape::Vec2
            | ValueShape::Vec3
            | ValueShape::Vec4
            | ValueShape::Quat
            | ValueShape::Color
    )
}

#[cfg(feature = "script-bridge")]
pub(crate) fn shape_from_u8(code: u8) -> Option<ValueShape> {
    Some(match code {
        2 => ValueShape::Float,
        3 => ValueShape::Vec2,
        4 => ValueShape::Vec3,
        5 => ValueShape::Vec4,
        6 => ValueShape::Quat,
        7 => ValueShape::Color,
        _ => return None,
    })
}

pub(crate) fn byte_count(shape: ValueShape) -> usize {
    match shape {
        ValueShape::Float => 4,
        ValueShape::Vec2 => 8,
        ValueShape::Vec3 => 12,
        ValueShape::Vec4 | ValueShape::Quat | ValueShape::Color => 16,
        _ => 0,
    }
}

pub(crate) fn components(value: &Value) -> [f32; 4] {
    match value {
        Value::Float(x) => [*x as f32, 0.0, 0.0, 0.0],
        Value::Vec2(v) => [v.x, v.y, 0.0, 0.0],
        Value::Vec3(v) => [v.x, v.y, v.z, 0.0],
        Value::Vec4(v) => v.to_array(),
        Value::Quat(q) => q.to_array(),
        Value::Color(c) => [c.r(), c.g(), c.b(), c.a()],
        _ => [0.0; 4],
    }
}

pub(crate) fn store_components(value: &Value, into: &mut [f32; 4]) {
    *into = components(value);
}

/// The value read from a target's parts. A color target whose parts leave
/// `0..=1`, such as an HDR material value, has no color to start from.
pub(crate) fn from_components(shape: ValueShape, parts: [f32; 4]) -> Option<Value> {
    if !parts.iter().all(|v| v.is_finite()) {
        return None;
    }
    let value = match (shape, parts) {
        (ValueShape::Color, [r, g, b, a]) => Value::Color(Color::try_new(r, g, b, a)?),
        _ => from_stored(shape, parts),
    };
    validated(value)
}

pub(crate) fn from_sample(shape: ValueShape, [x, y, z, w]: [f32; 4]) -> Option<Value> {
    if ![x, y, z, w].iter().all(|v| v.is_finite()) {
        return None;
    }
    Some(match shape {
        ValueShape::Float => Value::from_f32(x),
        ValueShape::Vec2 => Value::Vec2(Vector2::new(x, y)),
        ValueShape::Vec3 => Value::Vec3(Vector3::new(x, y, z)),
        ValueShape::Vec4 => Value::Vec4(Vector4::new(x, y, z, w)),
        ValueShape::Quat => normalized_quat(Quaternion::new(x, y, z, w)).map(Value::Quat)?,
        ValueShape::Color => Value::Color(acacia_core::engine::color(x, y, z, w)),
        _ => return None,
    })
}

pub(crate) fn from_stored(shape: ValueShape, [x, y, z, w]: [f32; 4]) -> Value {
    match shape {
        ValueShape::Float => Value::from_f32(x),
        ValueShape::Vec2 => Value::Vec2(Vector2::new(x, y)),
        ValueShape::Vec3 => Value::Vec3(Vector3::new(x, y, z)),
        ValueShape::Vec4 => Value::Vec4(Vector4::new(x, y, z, w)),
        ValueShape::Quat => Value::Quat(Quaternion::new(x, y, z, w)),
        ValueShape::Color => Value::Color(acacia_core::engine::color(x, y, z, w)),
        _ => Value::default_for(shape),
    }
}

pub(crate) fn validated(value: Value) -> Option<Value> {
    if !is_tween_shape(value.shape()) {
        return None;
    }
    match value {
        Value::Float(v) => {
            if v.is_finite() && (v as f32).is_finite() {
                Some(Value::from_f32(v as f32))
            } else {
                None
            }
        }
        Value::Quat(q) => normalized_quat(q).map(Value::Quat),
        Value::Color(c) if value.is_valid() => Some(Value::Color(c)),
        Value::Color(_) => None,
        other if other.is_finite() => Some(other),
        _ => None,
    }
}

pub(crate) fn saturated(value: &Value) -> Value {
    match value {
        Value::Color(c) => Value::Color(acacia_core::engine::color(
            c.r().clamp(0.0, 1.0),
            c.g().clamp(0.0, 1.0),
            c.b().clamp(0.0, 1.0),
            c.a().clamp(0.0, 1.0),
        )),
        other => other.clone(),
    }
}

pub(crate) fn adapter_value(value: &Value) -> Value {
    match value {
        Value::Color(c) => Value::Vec4(Vector4::new(c.r(), c.g(), c.b(), c.a())),
        other => other.clone(),
    }
}

pub(crate) fn normalized_quat(q: Quaternion) -> Option<Quaternion> {
    if !q.is_finite() {
        return None;
    }
    let scale = q.x.abs().max(q.y.abs()).max(q.z.abs()).max(q.w.abs());
    if scale <= f32::MIN_POSITIVE {
        return None;
    }
    let normalized = Quaternion::new(q.x / scale, q.y / scale, q.z / scale, q.w / scale).normalize();
    (normalized.is_finite() && normalized.length_squared() > 0.0).then_some(normalized)
}
