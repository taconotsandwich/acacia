//! Canonical per-shape interpolation rules shared by all value consumers.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Color, Quaternion, Vector2, Vector3, Vector4};

use crate::{Length, Value};

/// Linearly interpolate two `f64` scalars at normalized progress `t`.
pub fn lerp_f64(a: f64, b: f64, t: f32) -> f64 {
    if t == 0.0 {
        a
    } else if t == 1.0 {
        b
    } else {
        a + (b - a) * f64::from(t)
    }
}

/// Linearly interpolate two `f32` scalars at normalized progress `t`.
pub fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    if t == 0.0 {
        a
    } else if t == 1.0 {
        b
    } else {
        (f64::from(a) + (f64::from(b) - f64::from(a)) * f64::from(t)) as f32
    }
}

/// Linearly interpolate two [`Vector2`] values at normalized progress `t`.
pub fn lerp_vec2(a: Vector2, b: Vector2, t: f32) -> Vector2 {
    if t == 0.0 {
        a
    } else if t == 1.0 {
        b
    } else {
        a.lerp(b, t)
    }
}

/// Linearly interpolate two [`Vector3`] values at normalized progress `t`.
pub fn lerp_vec3(a: Vector3, b: Vector3, t: f32) -> Vector3 {
    if t == 0.0 {
        a
    } else if t == 1.0 {
        b
    } else {
        a.lerp(b, t)
    }
}

/// Linearly interpolate two [`Vector4`] values at normalized progress `t`.
pub fn lerp_vec4(a: Vector4, b: Vector4, t: f32) -> Vector4 {
    if t == 0.0 {
        a
    } else if t == 1.0 {
        b
    } else {
        a.lerp(b, t)
    }
}

/// Shortest-path spherical linear interpolation for two [`Quaternion`] values.
///
/// Degenerate non-finite or near-zero quaternions fall back to [`step`].
pub fn slerp_quat(a: Quaternion, b: Quaternion, t: f32) -> Quaternion {
    if !a.is_finite() || !b.is_finite() || a.length_squared() <= 1e-12 || b.length_squared() <= 1e-12 {
        return step(&a, &b, t);
    }
    let a = a.to_glam().normalize();
    let b = b.to_glam().normalize();
    let blended = if t == 0.0 {
        a
    } else if t == 1.0 {
        b
    } else {
        a.slerp(if a.dot(b) < 0.0 { -b } else { b }, t).normalize()
    };
    blended.to_script()
}

/// Interpolate two sRGB [`Color`] values in linear-light space and encode back to sRGB.
pub fn blend_color(a: Color, b: Color, t: f32) -> Color {
    if t == 0.0 {
        return a;
    }
    if t == 1.0 {
        return b;
    }
    Color::from_linear(a.to_linear().lerp(b.to_linear(), t))
}

/// Interpolate two [`Length`] values when their units match; step discretely otherwise.
pub fn lerp_length(a: Length, b: Length, t: f32) -> Length {
    if a.unit == b.unit {
        Length::new(lerp_f32(a.value, b.value, t), a.unit)
    } else {
        step(&a, &b, t)
    }
}

/// Discrete step interpolation flipping at the 50% midpoint (`t < 0.5`).
pub fn step<T: Clone>(a: &T, b: &T, t: f32) -> T {
    if t < 0.5 || t.is_nan() { a.clone() } else { b.clone() }
}

/// Canonical per-shape interpolation for dynamic [`Value`] pairs.
///
/// Continuous shapes blend (`lerp`, `slerp`, or linear-light `Color` blend).
/// Discrete shapes, mismatched `LengthUnit`s, and mismatched shapes step discretely.
pub fn interpolate(a: &Value, b: &Value, t: f32) -> Value {
    match (a, b) {
        (Value::Float(a), Value::Float(b)) => Value::Float(lerp_f64(*a, *b, t)),
        (Value::Vec2(a), Value::Vec2(b)) => Value::Vec2(lerp_vec2(*a, *b, t)),
        (Value::Vec3(a), Value::Vec3(b)) => Value::Vec3(lerp_vec3(*a, *b, t)),
        (Value::Vec4(a), Value::Vec4(b)) => Value::Vec4(lerp_vec4(*a, *b, t)),
        (Value::Quat(a), Value::Quat(b)) => Value::Quat(slerp_quat(*a, *b, t)),
        (Value::Color(a), Value::Color(b)) => Value::Color(blend_color(*a, *b, t)),
        (Value::Length(a), Value::Length(b)) => Value::Length(lerp_length(*a, *b, t)),
        _ => step(a, b, t),
    }
}
