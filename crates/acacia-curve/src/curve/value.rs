use acacia_core::Color;
use acacia_value::{
    Length, Value, blend_color, interpolate, lerp_f32, lerp_f64, lerp_length, lerp_vec2, lerp_vec3, lerp_vec4,
    slerp_quat, step,
};
use glam::{Quat, Vec2, Vec3, Vec4};

use crate::CurveKey;
use crate::segment::CubicSegment;

/// Value types supported by [`crate::Curve::sample`].
pub trait CurveValue: Clone {
    /// Neutral fallback returned when sampling an empty curve.
    fn zero() -> Self;
    fn is_finite_value(&self) -> bool;
    fn step_value(a: &Self, b: &Self, t: f32) -> Self;
    fn lerp_value(a: &Self, b: &Self, t: f32) -> Self;
    fn catmull_rom(p0: &Self, p1: &Self, p2: &Self, p3: &Self, t: f32) -> Self;
    fn cubic_hermite(k0: &CurveKey<Self>, k1: &CurveKey<Self>, t: f32) -> Self;
    fn validate_hermite_segment(k0: &CurveKey<Self>, k1: &CurveKey<Self>) -> bool;
}

/// The `f64` Hermite segments of each lane between two keys whose values have `N` `f32`
/// lanes. Each tangent is per unit of time, so the span scales it into a velocity per
/// unit of the segment parameter.
fn hermite_lanes<T: Copy, const N: usize>(
    k0: &CurveKey<T>,
    k1: &CurveKey<T>,
    zero: T,
    lanes: impl Fn(T) -> [f32; N],
) -> [CubicSegment<f64>; N] {
    let span = f64::from(k1.time) - f64::from(k0.time);
    let (start, end) = (lanes(k0.value), lanes(k1.value));
    let start_velocity = lanes(k0.out_tangent.unwrap_or(zero));
    let end_velocity = lanes(k1.in_tangent.unwrap_or(zero));
    core::array::from_fn(|lane| {
        CubicSegment::hermite(
            f64::from(start[lane]),
            span * f64::from(start_velocity[lane]),
            f64::from(end[lane]),
            span * f64::from(end_velocity[lane]),
        )
    })
}

/// The Hermite segment between two scalar keys, evaluated in `f64`.
pub(crate) fn hermite_segment(k0: &CurveKey<f32>, k1: &CurveKey<f32>) -> CubicSegment<f64> {
    let [segment] = hermite_lanes(k0, k1, 0.0, |value| [value]);
    segment
}

/// Each lane of the Hermite segment between two keys at parameter `t`.
fn hermite_values<T: Copy, const N: usize>(
    k0: &CurveKey<T>,
    k1: &CurveKey<T>,
    zero: T,
    lanes: impl Fn(T) -> [f32; N],
    t: f32,
) -> [f32; N] {
    hermite_lanes(k0, k1, zero, lanes).map(|segment| segment.value(f64::from(t)) as f32)
}

/// Whether every lane of a Hermite segment stays within the `f32` range where it turns.
fn hermite_lanes_fit<const N: usize>(segments: [CubicSegment<f64>; N]) -> bool {
    segments.into_iter().all(|segment| {
        segment
            .turning_parameters()
            .all(|u| segment.value(u).abs() <= f64::from(f32::MAX))
    })
}

/// Each lane of the uniform Catmull-Rom segment through `p1..p2` at parameter `t`,
/// evaluated in `f64`.
fn catmull_rom_values<T: Copy, const N: usize>(points: [T; 4], lanes: impl Fn(T) -> [f32; N], t: f32) -> [f32; N] {
    let [p0, p1, p2, p3] = points.map(lanes);
    core::array::from_fn(|lane| {
        let segment = CubicSegment::catmull_rom(
            f64::from(p0[lane]),
            f64::from(p1[lane]),
            f64::from(p2[lane]),
            f64::from(p3[lane]),
        );
        segment.value(f64::from(t)) as f32
    })
}

impl CurveValue for f32 {
    fn zero() -> Self {
        0.0
    }
    fn is_finite_value(&self) -> bool {
        self.is_finite()
    }
    fn step_value(a: &Self, b: &Self, t: f32) -> Self {
        step(a, b, t)
    }
    fn lerp_value(a: &Self, b: &Self, t: f32) -> Self {
        lerp_f32(*a, *b, t)
    }
    fn catmull_rom(p0: &Self, p1: &Self, p2: &Self, p3: &Self, t: f32) -> Self {
        let [value] = catmull_rom_values([*p0, *p1, *p2, *p3], |value| [value], t);
        value
    }
    fn cubic_hermite(k0: &CurveKey<Self>, k1: &CurveKey<Self>, t: f32) -> Self {
        hermite_segment(k0, k1).value(f64::from(t)) as f32
    }
    fn validate_hermite_segment(k0: &CurveKey<Self>, k1: &CurveKey<Self>) -> bool {
        hermite_lanes_fit([hermite_segment(k0, k1)])
    }
}

impl CurveValue for f64 {
    fn zero() -> Self {
        0.0
    }
    fn is_finite_value(&self) -> bool {
        self.is_finite()
    }
    fn step_value(a: &Self, b: &Self, t: f32) -> Self {
        step(a, b, t)
    }
    fn lerp_value(a: &Self, b: &Self, t: f32) -> Self {
        lerp_f64(*a, *b, t)
    }
    fn catmull_rom(p0: &Self, p1: &Self, p2: &Self, p3: &Self, t: f32) -> Self {
        CubicSegment::catmull_rom(*p0, *p1, *p2, *p3).value(f64::from(t))
    }
    fn cubic_hermite(k0: &CurveKey<Self>, k1: &CurveKey<Self>, t: f32) -> Self {
        let span = f64::from(k1.time) - f64::from(k0.time);
        let segment = CubicSegment::hermite(
            k0.value,
            span * k0.out_tangent.unwrap_or(0.0),
            k1.value,
            span * k1.in_tangent.unwrap_or(0.0),
        );
        segment.value(f64::from(t))
    }
    fn validate_hermite_segment(k0: &CurveKey<Self>, k1: &CurveKey<Self>) -> bool {
        [
            k0.value,
            k1.value,
            k0.out_tangent.unwrap_or(0.0),
            k1.in_tangent.unwrap_or(0.0),
        ]
        .into_iter()
        .all(f64::is_finite)
    }
}

impl CurveValue for Vec2 {
    fn zero() -> Self {
        Self::ZERO
    }
    fn is_finite_value(&self) -> bool {
        self.is_finite()
    }
    fn step_value(a: &Self, b: &Self, t: f32) -> Self {
        step(a, b, t)
    }
    fn lerp_value(a: &Self, b: &Self, t: f32) -> Self {
        lerp_vec2(*a, *b, t)
    }
    fn catmull_rom(p0: &Self, p1: &Self, p2: &Self, p3: &Self, t: f32) -> Self {
        Self::from_array(catmull_rom_values(
            [*p0, *p1, *p2, *p3],
            |value: Self| value.to_array(),
            t,
        ))
    }
    fn cubic_hermite(k0: &CurveKey<Self>, k1: &CurveKey<Self>, t: f32) -> Self {
        Self::from_array(hermite_values(k0, k1, Self::ZERO, |value: Self| value.to_array(), t))
    }
    fn validate_hermite_segment(k0: &CurveKey<Self>, k1: &CurveKey<Self>) -> bool {
        hermite_lanes_fit(hermite_lanes(k0, k1, Self::ZERO, |value: Self| value.to_array()))
    }
}

impl CurveValue for Vec3 {
    fn zero() -> Self {
        Self::ZERO
    }
    fn is_finite_value(&self) -> bool {
        self.is_finite()
    }
    fn step_value(a: &Self, b: &Self, t: f32) -> Self {
        step(a, b, t)
    }
    fn lerp_value(a: &Self, b: &Self, t: f32) -> Self {
        lerp_vec3(*a, *b, t)
    }
    fn catmull_rom(p0: &Self, p1: &Self, p2: &Self, p3: &Self, t: f32) -> Self {
        Self::from_array(catmull_rom_values(
            [*p0, *p1, *p2, *p3],
            |value: Self| value.to_array(),
            t,
        ))
    }
    fn cubic_hermite(k0: &CurveKey<Self>, k1: &CurveKey<Self>, t: f32) -> Self {
        Self::from_array(hermite_values(k0, k1, Self::ZERO, |value: Self| value.to_array(), t))
    }
    fn validate_hermite_segment(k0: &CurveKey<Self>, k1: &CurveKey<Self>) -> bool {
        hermite_lanes_fit(hermite_lanes(k0, k1, Self::ZERO, |value: Self| value.to_array()))
    }
}

impl CurveValue for Vec4 {
    fn zero() -> Self {
        Self::ZERO
    }
    fn is_finite_value(&self) -> bool {
        self.is_finite()
    }
    fn step_value(a: &Self, b: &Self, t: f32) -> Self {
        step(a, b, t)
    }
    fn lerp_value(a: &Self, b: &Self, t: f32) -> Self {
        lerp_vec4(*a, *b, t)
    }
    fn catmull_rom(p0: &Self, p1: &Self, p2: &Self, p3: &Self, t: f32) -> Self {
        Self::from_array(catmull_rom_values(
            [*p0, *p1, *p2, *p3],
            |value: Self| value.to_array(),
            t,
        ))
    }
    fn cubic_hermite(k0: &CurveKey<Self>, k1: &CurveKey<Self>, t: f32) -> Self {
        Self::from_array(hermite_values(k0, k1, Self::ZERO, |value: Self| value.to_array(), t))
    }
    fn validate_hermite_segment(k0: &CurveKey<Self>, k1: &CurveKey<Self>) -> bool {
        hermite_lanes_fit(hermite_lanes(k0, k1, Self::ZERO, |value: Self| value.to_array()))
    }
}

impl CurveValue for Quat {
    fn zero() -> Self {
        Self::IDENTITY
    }
    fn is_finite_value(&self) -> bool {
        self.is_finite()
    }
    fn step_value(a: &Self, b: &Self, t: f32) -> Self {
        step(a, b, t)
    }
    fn lerp_value(a: &Self, b: &Self, t: f32) -> Self {
        slerp_quat(*a, *b, t)
    }
    fn catmull_rom(_p0: &Self, p1: &Self, p2: &Self, _p3: &Self, t: f32) -> Self {
        slerp_quat(*p1, *p2, t)
    }
    fn cubic_hermite(k0: &CurveKey<Self>, k1: &CurveKey<Self>, t: f32) -> Self {
        slerp_quat(k0.value, k1.value, t)
    }
    fn validate_hermite_segment(k0: &CurveKey<Self>, k1: &CurveKey<Self>) -> bool {
        k0.value.is_finite() && k1.value.is_finite()
    }
}

impl CurveValue for Color {
    fn zero() -> Self {
        Self::CLEAR
    }
    fn is_finite_value(&self) -> bool {
        [self.r, self.g, self.b, self.a].into_iter().all(f32::is_finite)
    }
    fn step_value(a: &Self, b: &Self, t: f32) -> Self {
        step(a, b, t)
    }
    fn lerp_value(a: &Self, b: &Self, t: f32) -> Self {
        blend_color(*a, *b, t)
    }
    fn catmull_rom(p0: &Self, p1: &Self, p2: &Self, p3: &Self, t: f32) -> Self {
        let blended = Vec4::catmull_rom(&p0.to_linear(), &p1.to_linear(), &p2.to_linear(), &p3.to_linear(), t);
        Self::from_linear(blended)
    }
    fn cubic_hermite(k0: &CurveKey<Self>, k1: &CurveKey<Self>, t: f32) -> Self {
        let l0 = CurveKey::hermite(
            k0.time,
            k0.value.to_linear(),
            k0.in_tangent.map_or(Vec4::ZERO, Color::to_linear),
            k0.out_tangent.map_or(Vec4::ZERO, Color::to_linear),
        );
        let l1 = CurveKey::hermite(
            k1.time,
            k1.value.to_linear(),
            k1.in_tangent.map_or(Vec4::ZERO, Color::to_linear),
            k1.out_tangent.map_or(Vec4::ZERO, Color::to_linear),
        );
        Self::from_linear(Vec4::cubic_hermite(&l0, &l1, t))
    }
    fn validate_hermite_segment(k0: &CurveKey<Self>, k1: &CurveKey<Self>) -> bool {
        k0.value.is_finite_value() && k1.value.is_finite_value()
    }
}

impl CurveValue for Length {
    fn zero() -> Self {
        Self::px(0.0)
    }
    fn is_finite_value(&self) -> bool {
        self.is_finite()
    }
    fn step_value(a: &Self, b: &Self, t: f32) -> Self {
        step(a, b, t)
    }
    fn lerp_value(a: &Self, b: &Self, t: f32) -> Self {
        lerp_length(*a, *b, t)
    }
    fn catmull_rom(p0: &Self, p1: &Self, p2: &Self, p3: &Self, t: f32) -> Self {
        if p0.unit == p1.unit && p1.unit == p2.unit && p2.unit == p3.unit {
            let [value] = catmull_rom_values([*p0, *p1, *p2, *p3], |length| [length.value], t);
            Self::new(value, p1.unit)
        } else {
            step(p1, p2, t)
        }
    }
    fn cubic_hermite(k0: &CurveKey<Self>, k1: &CurveKey<Self>, t: f32) -> Self {
        if k0.value.unit == k1.value.unit {
            let scalar = |key: &CurveKey<Self>| CurveKey {
                time: key.time,
                value: key.value.value,
                in_tangent: key.in_tangent.filter(|x| x.unit == key.value.unit).map(|x| x.value),
                out_tangent: key.out_tangent.filter(|x| x.unit == key.value.unit).map(|x| x.value),
                ease: key.ease,
            };
            let value = hermite_segment(&scalar(k0), &scalar(k1)).value(f64::from(t));
            Self::new(value as f32, k0.value.unit)
        } else {
            step(&k0.value, &k1.value, t)
        }
    }
    fn validate_hermite_segment(k0: &CurveKey<Self>, k1: &CurveKey<Self>) -> bool {
        k0.value.is_finite() && k1.value.is_finite()
    }
}

impl CurveValue for Value {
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
                Self::Vec2(Vec2::catmull_rom(a, b, c, d, t))
            }
            (Self::Vec3(a), Self::Vec3(b), Self::Vec3(c), Self::Vec3(d)) => {
                Self::Vec3(Vec3::catmull_rom(a, b, c, d, t))
            }
            (Self::Vec4(a), Self::Vec4(b), Self::Vec4(c), Self::Vec4(d)) => {
                Self::Vec4(Vec4::catmull_rom(a, b, c, d, t))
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
        match (&k0.value, &k1.value) {
            (Self::Float(a), Self::Float(b)) => {
                let m = match &k0.out_tangent {
                    Some(Self::Float(v)) => *v,
                    _ => 0.0,
                };
                let n = match &k1.in_tangent {
                    Some(Self::Float(v)) => *v,
                    _ => 0.0,
                };
                Self::Float(f64::cubic_hermite(
                    &CurveKey::hermite(k0.time, *a, 0.0, m),
                    &CurveKey::hermite(k1.time, *b, n, 0.0),
                    t,
                ))
            }
            (Self::Vec2(a), Self::Vec2(b)) => {
                let m = match &k0.out_tangent {
                    Some(Self::Vec2(v)) => *v,
                    _ => Vec2::ZERO,
                };
                let n = match &k1.in_tangent {
                    Some(Self::Vec2(v)) => *v,
                    _ => Vec2::ZERO,
                };
                Self::Vec2(Vec2::cubic_hermite(
                    &CurveKey::hermite(k0.time, *a, Vec2::ZERO, m),
                    &CurveKey::hermite(k1.time, *b, n, Vec2::ZERO),
                    t,
                ))
            }
            (Self::Vec3(a), Self::Vec3(b)) => {
                let m = match &k0.out_tangent {
                    Some(Self::Vec3(v)) => *v,
                    _ => Vec3::ZERO,
                };
                let n = match &k1.in_tangent {
                    Some(Self::Vec3(v)) => *v,
                    _ => Vec3::ZERO,
                };
                Self::Vec3(Vec3::cubic_hermite(
                    &CurveKey::hermite(k0.time, *a, Vec3::ZERO, m),
                    &CurveKey::hermite(k1.time, *b, n, Vec3::ZERO),
                    t,
                ))
            }
            (Self::Vec4(a), Self::Vec4(b)) => {
                let m = match &k0.out_tangent {
                    Some(Self::Vec4(v)) => *v,
                    _ => Vec4::ZERO,
                };
                let n = match &k1.in_tangent {
                    Some(Self::Vec4(v)) => *v,
                    _ => Vec4::ZERO,
                };
                Self::Vec4(Vec4::cubic_hermite(
                    &CurveKey::hermite(k0.time, *a, Vec4::ZERO, m),
                    &CurveKey::hermite(k1.time, *b, n, Vec4::ZERO),
                    t,
                ))
            }
            (Self::Quat(a), Self::Quat(b)) => Self::Quat(slerp_quat(*a, *b, t)),
            (Self::Color(a), Self::Color(b)) => {
                let m = match &k0.out_tangent {
                    Some(Self::Color(v)) => Some(*v),
                    _ => None,
                };
                let n = match &k1.in_tangent {
                    Some(Self::Color(v)) => Some(*v),
                    _ => None,
                };
                let l0 = CurveKey {
                    time: k0.time,
                    value: *a,
                    in_tangent: None,
                    out_tangent: m,
                    ease: k0.ease,
                };
                let l1 = CurveKey {
                    time: k1.time,
                    value: *b,
                    in_tangent: n,
                    out_tangent: None,
                    ease: k1.ease,
                };
                Self::Color(Color::cubic_hermite(&l0, &l1, t))
            }
            (Self::Length(a), Self::Length(b)) => {
                let m = match &k0.out_tangent {
                    Some(Self::Length(v)) => Some(*v),
                    _ => None,
                };
                let n = match &k1.in_tangent {
                    Some(Self::Length(v)) => Some(*v),
                    _ => None,
                };
                let l0 = CurveKey {
                    time: k0.time,
                    value: *a,
                    in_tangent: None,
                    out_tangent: m,
                    ease: k0.ease,
                };
                let l1 = CurveKey {
                    time: k1.time,
                    value: *b,
                    in_tangent: n,
                    out_tangent: None,
                    ease: k1.ease,
                };
                Self::Length(Length::cubic_hermite(&l0, &l1, t))
            }
            _ => step(&k0.value, &k1.value, t),
        }
    }
    fn validate_hermite_segment(k0: &CurveKey<Self>, k1: &CurveKey<Self>) -> bool {
        k0.value.is_finite()
            && k1.value.is_finite()
            && k0.out_tangent.as_ref().is_none_or(Value::is_finite)
            && k1.in_tangent.as_ref().is_none_or(Value::is_finite)
    }
}
