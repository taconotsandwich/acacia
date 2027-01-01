//! [`CurveValue`] for dynamically typed [`Value`]s: each continuous shape samples as its
//! typed curve, and mismatched or discrete shapes step.

use acacia_core::{Color, Quaternion, Vector2, Vector3, Vector4};
use acacia_value::{Length, Value, interpolate, slerp_quat, step};

use super::CurveValue;
use crate::{CurveInterpolation, CurveKey};

/// The keys of a dynamic segment read as one typed shape, with tangents of other shapes
/// dropped, or `None` when a key holds another shape.
fn typed_keys<U>(
    k0: &CurveKey<Value>,
    k1: &CurveKey<Value>,
    shape: impl Fn(&Value) -> Option<U>,
) -> Option<(CurveKey<U>, CurveKey<U>)> {
    let typed = |key: &CurveKey<Value>| {
        Some(CurveKey {
            time: key.time,
            value: shape(&key.value)?,
            in_tangent: key.in_tangent.as_ref().and_then(&shape),
            out_tangent: key.out_tangent.as_ref().and_then(&shape),
            in_weight: key.in_weight,
            out_weight: key.out_weight,
            ease: key.ease,
        })
    };
    Some((typed(k0)?, typed(k1)?))
}

/// How fast a dynamic segment changes when its keys and, for a `CubicSpline`, its neighbours
/// all hold the shape `shape` reads.
fn typed_rate<U: CurveValue>(
    interpolation: CurveInterpolation,
    [p0, p3]: [&Value; 2],
    (k0, k1): (&CurveKey<Value>, &CurveKey<Value>),
    shape: impl Fn(&Value) -> Option<U>,
    t: f32,
    scale: f64,
) -> Option<U::Rate> {
    let (k0, k1) = typed_keys(k0, k1, &shape)?;
    let neighbours = match interpolation {
        CurveInterpolation::CubicSpline => [shape(p0)?, shape(p3)?],
        _ => [k0.value.clone(), k1.value.clone()],
    };
    Some(U::segment_rate(
        interpolation,
        [&neighbours[0], &neighbours[1]],
        &k0,
        &k1,
        t,
        scale,
    ))
}

const fn float(value: &Value) -> Option<f64> {
    match value {
        Value::Float(v) => Some(*v),
        _ => None,
    }
}

const fn vec2(value: &Value) -> Option<Vector2> {
    match value {
        Value::Vec2(v) => Some(*v),
        _ => None,
    }
}

const fn vec3(value: &Value) -> Option<Vector3> {
    match value {
        Value::Vec3(v) => Some(*v),
        _ => None,
    }
}

const fn vec4(value: &Value) -> Option<Vector4> {
    match value {
        Value::Vec4(v) => Some(*v),
        _ => None,
    }
}

const fn quat(value: &Value) -> Option<Quaternion> {
    match value {
        Value::Quat(v) => Some(*v),
        _ => None,
    }
}

const fn color(value: &Value) -> Option<Color> {
    match value {
        Value::Color(v) => Some(*v),
        _ => None,
    }
}

const fn length(value: &Value) -> Option<Length> {
    match value {
        Value::Length(v) => Some(*v),
        _ => None,
    }
}

impl CurveValue for Value {
    /// The rate of the shape the keys hold: a `Vector3` angular velocity for `Quaternion`, a linear-light
    /// `Vector4` for `Color`, and `Float(0.0)` for shapes that only step.
    type Rate = Self;

    fn zero() -> Self {
        Self::Float(0.0)
    }
    fn is_finite_value(&self) -> bool {
        self.is_finite()
    }
    fn step_value(a: &Self, b: &Self, t: f32) -> Self {
        step(a, b, t)
    }
    fn lerp_value(a: &Self, b: &Self, t: f32) -> Self {
        interpolate(a, b, t)
    }
    fn catmull_rom(p0: &Self, p1: &Self, p2: &Self, p3: &Self, t: f32) -> Self {
        match (p0, p1, p2, p3) {
            (Self::Float(a), Self::Float(b), Self::Float(c), Self::Float(d)) => {
                Self::Float(f64::catmull_rom(a, b, c, d, t))
            }
            (Self::Vec2(a), Self::Vec2(b), Self::Vec2(c), Self::Vec2(d)) => {
                Self::Vec2(Vector2::catmull_rom(a, b, c, d, t))
            }
            (Self::Vec3(a), Self::Vec3(b), Self::Vec3(c), Self::Vec3(d)) => {
                Self::Vec3(Vector3::catmull_rom(a, b, c, d, t))
            }
            (Self::Vec4(a), Self::Vec4(b), Self::Vec4(c), Self::Vec4(d)) => {
                Self::Vec4(Vector4::catmull_rom(a, b, c, d, t))
            }
            (Self::Quat(_), Self::Quat(b), Self::Quat(c), Self::Quat(_)) => Self::Quat(slerp_quat(*b, *c, t)),
            (Self::Color(a), Self::Color(b), Self::Color(c), Self::Color(d)) => {
                Self::Color(Color::catmull_rom(a, b, c, d, t))
            }
            (Self::Length(a), Self::Length(b), Self::Length(c), Self::Length(d)) => {
                Self::Length(Length::catmull_rom(a, b, c, d, t))
            }
            _ => step(p1, p2, t),
        }
    }
    fn cubic_hermite(k0: &CurveKey<Self>, k1: &CurveKey<Self>, t: f32) -> Self {
        let sampled = match &k0.value {
            Self::Float(_) => typed_keys(k0, k1, float).map(|(a, b)| Self::Float(f64::cubic_hermite(&a, &b, t))),
            Self::Vec2(_) => typed_keys(k0, k1, vec2).map(|(a, b)| Self::Vec2(Vector2::cubic_hermite(&a, &b, t))),
            Self::Vec3(_) => typed_keys(k0, k1, vec3).map(|(a, b)| Self::Vec3(Vector3::cubic_hermite(&a, &b, t))),
            Self::Vec4(_) => typed_keys(k0, k1, vec4).map(|(a, b)| Self::Vec4(Vector4::cubic_hermite(&a, &b, t))),
            Self::Quat(_) => typed_keys(k0, k1, quat).map(|(a, b)| Self::Quat(slerp_quat(a.value, b.value, t))),
            Self::Color(_) => typed_keys(k0, k1, color).map(|(a, b)| Self::Color(Color::cubic_hermite(&a, &b, t))),
            Self::Length(_) => typed_keys(k0, k1, length).map(|(a, b)| Self::Length(Length::cubic_hermite(&a, &b, t))),
            _ => None,
        };
        sampled.unwrap_or_else(|| step(&k0.value, &k1.value, t))
    }
    fn validate_hermite_segment(k0: &CurveKey<Self>, k1: &CurveKey<Self>) -> bool {
        k0.value.is_finite()
            && k1.value.is_finite()
            && k0.out_tangent.as_ref().is_none_or(Value::is_finite)
            && k1.in_tangent.as_ref().is_none_or(Value::is_finite)
    }
    fn segment_rate(
        interpolation: CurveInterpolation,
        neighbours: [&Self; 2],
        k0: &CurveKey<Self>,
        k1: &CurveKey<Self>,
        t: f32,
        scale: f64,
    ) -> Self {
        let keys = (k0, k1);
        let rate = match &k0.value {
            Self::Float(_) => typed_rate(interpolation, neighbours, keys, float, t, scale).map(Self::Float),
            Self::Vec2(_) => typed_rate(interpolation, neighbours, keys, vec2, t, scale).map(Self::Vec2),
            Self::Vec3(_) => typed_rate(interpolation, neighbours, keys, vec3, t, scale).map(Self::Vec3),
            Self::Vec4(_) => typed_rate(interpolation, neighbours, keys, vec4, t, scale).map(Self::Vec4),
            Self::Quat(_) => typed_rate(interpolation, neighbours, keys, quat, t, scale).map(Self::Vec3),
            Self::Color(_) => typed_rate(interpolation, neighbours, keys, color, t, scale).map(Self::Vec4),
            Self::Length(_) => typed_rate(interpolation, neighbours, keys, length, t, scale).map(Self::Length),
            _ => None,
        };
        rate.unwrap_or(Self::Float(0.0))
    }
    fn advance(value: &Self, rate: &Self, time: f32) -> Self {
        match (value, rate) {
            (Self::Float(v), Self::Float(r)) => Self::Float(f64::advance(v, r, time)),
            (Self::Vec2(v), Self::Vec2(r)) => Self::Vec2(Vector2::advance(v, r, time)),
            (Self::Vec3(v), Self::Vec3(r)) => Self::Vec3(Vector3::advance(v, r, time)),
            (Self::Vec4(v), Self::Vec4(r)) => Self::Vec4(Vector4::advance(v, r, time)),
            (Self::Quat(v), Self::Vec3(r)) => Self::Quat(Quaternion::advance(v, r, time)),
            (Self::Color(v), Self::Vec4(r)) => Self::Color(Color::advance(v, r, time)),
            (Self::Length(v), Self::Length(r)) => Self::Length(Length::advance(v, r, time)),
            _ => value.clone(),
        }
    }
}
