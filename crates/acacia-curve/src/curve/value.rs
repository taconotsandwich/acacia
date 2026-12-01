use acacia_core::Color;
use acacia_value::{
    Length, Value, blend_color, interpolate, lerp_f32, lerp_f64, lerp_length, lerp_vec2, lerp_vec3, lerp_vec4,
    slerp_quat, step,
};
use glam::{Quat, Vec2, Vec3, Vec4};

use crate::CurveKey;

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

/// Cubic Hermite polynomial coefficients `[a, b, c, d]` for `((a*t + b)*t + c)*t + d` over `t in [0, 1]`.
pub fn hermite_coefficients(t0: f32, t1: f32, p: f32, q: f32, out_tangent: f32, in_tangent: f32) -> [f64; 4] {
    let span = f64::from(t1) - f64::from(t0);
    let (p, q) = (f64::from(p), f64::from(q));
    let (m, n) = (span * f64::from(out_tangent), span * f64::from(in_tangent));
    [2.0 * p - 2.0 * q + m + n, -3.0 * p + 3.0 * q - 2.0 * m - n, m, p]
}

fn eval_hermite_f64(t0: f32, t1: f32, p: f32, q: f32, out_tangent: f32, in_tangent: f32, alpha: f32) -> f32 {
    let [a, b, c, d] = hermite_coefficients(t0, t1, p, q, out_tangent, in_tangent);
    let t = f64::from(alpha);
    (((a * t + b) * t + c) * t + d) as f32
}

fn validate_hermite_scalar_f32(t0: f32, t1: f32, p: f32, q: f32, out_tangent: f32, in_tangent: f32) -> bool {
    let [a, b, c, d] = hermite_coefficients(t0, t1, p, q, out_tangent, in_tangent);
    let valid = |t: f64| !(0.0..=1.0).contains(&t) || (((a * t + b) * t + c) * t + d).abs() <= f64::from(f32::MAX);
    let discriminant = b * b - 3.0 * a * c;
    if a == 0.0 && b != 0.0 && !valid(-c / (2.0 * b)) {
        return false;
    }
    if a != 0.0
        && discriminant >= 0.0
        && (!valid((-b + libm::sqrt(discriminant)) / (3.0 * a)) || !valid((-b - libm::sqrt(discriminant)) / (3.0 * a)))
    {
        return false;
    }
    true
}

#[inline]
fn catmull_rom_f64(p0: f64, p1: f64, p2: f64, p3: f64, t: f32) -> f64 {
    let t = f64::from(t);
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

#[inline]
fn catmull_rom_f32_val(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

#[inline]
fn hermite_pair(k0: &CurveKey<f32>, k1: &CurveKey<f32>, alpha: f32) -> f32 {
    eval_hermite_f64(
        k0.time,
        k1.time,
        k0.value,
        k1.value,
        k0.out_tangent.unwrap_or(0.0),
        k1.in_tangent.unwrap_or(0.0),
        alpha,
    )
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
        catmull_rom_f32_val(*p0, *p1, *p2, *p3, t)
    }
    fn cubic_hermite(k0: &CurveKey<Self>, k1: &CurveKey<Self>, t: f32) -> Self {
        hermite_pair(k0, k1, t)
    }
    fn validate_hermite_segment(k0: &CurveKey<Self>, k1: &CurveKey<Self>) -> bool {
        validate_hermite_scalar_f32(
            k0.time,
            k1.time,
            k0.value,
            k1.value,
            k0.out_tangent.unwrap_or(0.0),
            k1.in_tangent.unwrap_or(0.0),
        )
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
        catmull_rom_f64(*p0, *p1, *p2, *p3, t)
    }
    fn cubic_hermite(k0: &CurveKey<Self>, k1: &CurveKey<Self>, alpha: f32) -> Self {
        let span = f64::from(k1.time) - f64::from(k0.time);
        let (p, q) = (k0.value, k1.value);
        let (m, n) = (
            span * k0.out_tangent.unwrap_or(0.0),
            span * k1.in_tangent.unwrap_or(0.0),
        );
        let a = 2.0 * p - 2.0 * q + m + n;
        let b = -3.0 * p + 3.0 * q - 2.0 * m - n;
        let t = f64::from(alpha);
        ((a * t + b) * t + m) * t + p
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
        let t2 = t * t;
        let t3 = t2 * t;
        ((*p1 * 2.0)
            + (-*p0 + *p2) * t
            + (*p0 * 2.0 - *p1 * 5.0 + *p2 * 4.0 - *p3) * t2
            + (-*p0 + *p1 * 3.0 - *p2 * 3.0 + *p3) * t3)
            * 0.5
    }
    fn cubic_hermite(k0: &CurveKey<Self>, k1: &CurveKey<Self>, t: f32) -> Self {
        let m = k0.out_tangent.unwrap_or(Self::ZERO);
        let n = k1.in_tangent.unwrap_or(Self::ZERO);
        Self::new(
            eval_hermite_f64(k0.time, k1.time, k0.value.x, k1.value.x, m.x, n.x, t),
            eval_hermite_f64(k0.time, k1.time, k0.value.y, k1.value.y, m.y, n.y, t),
        )
    }
    fn validate_hermite_segment(k0: &CurveKey<Self>, k1: &CurveKey<Self>) -> bool {
        let m = k0.out_tangent.unwrap_or(Self::ZERO);
        let n = k1.in_tangent.unwrap_or(Self::ZERO);
        validate_hermite_scalar_f32(k0.time, k1.time, k0.value.x, k1.value.x, m.x, n.x)
            && validate_hermite_scalar_f32(k0.time, k1.time, k0.value.y, k1.value.y, m.y, n.y)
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
        let t2 = t * t;
        let t3 = t2 * t;
        ((*p1 * 2.0)
            + (-*p0 + *p2) * t
            + (*p0 * 2.0 - *p1 * 5.0 + *p2 * 4.0 - *p3) * t2
            + (-*p0 + *p1 * 3.0 - *p2 * 3.0 + *p3) * t3)
            * 0.5
    }
    fn cubic_hermite(k0: &CurveKey<Self>, k1: &CurveKey<Self>, t: f32) -> Self {
        let m = k0.out_tangent.unwrap_or(Self::ZERO);
        let n = k1.in_tangent.unwrap_or(Self::ZERO);
        Self::new(
            eval_hermite_f64(k0.time, k1.time, k0.value.x, k1.value.x, m.x, n.x, t),
            eval_hermite_f64(k0.time, k1.time, k0.value.y, k1.value.y, m.y, n.y, t),
            eval_hermite_f64(k0.time, k1.time, k0.value.z, k1.value.z, m.z, n.z, t),
        )
    }
    fn validate_hermite_segment(k0: &CurveKey<Self>, k1: &CurveKey<Self>) -> bool {
        let m = k0.out_tangent.unwrap_or(Self::ZERO);
        let n = k1.in_tangent.unwrap_or(Self::ZERO);
        validate_hermite_scalar_f32(k0.time, k1.time, k0.value.x, k1.value.x, m.x, n.x)
            && validate_hermite_scalar_f32(k0.time, k1.time, k0.value.y, k1.value.y, m.y, n.y)
            && validate_hermite_scalar_f32(k0.time, k1.time, k0.value.z, k1.value.z, m.z, n.z)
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
        let t2 = t * t;
        let t3 = t2 * t;
        ((*p1 * 2.0)
            + (-*p0 + *p2) * t
            + (*p0 * 2.0 - *p1 * 5.0 + *p2 * 4.0 - *p3) * t2
            + (-*p0 + *p1 * 3.0 - *p2 * 3.0 + *p3) * t3)
            * 0.5
    }
    fn cubic_hermite(k0: &CurveKey<Self>, k1: &CurveKey<Self>, t: f32) -> Self {
        let m = k0.out_tangent.unwrap_or(Self::ZERO);
        let n = k1.in_tangent.unwrap_or(Self::ZERO);
        Self::new(
            eval_hermite_f64(k0.time, k1.time, k0.value.x, k1.value.x, m.x, n.x, t),
            eval_hermite_f64(k0.time, k1.time, k0.value.y, k1.value.y, m.y, n.y, t),
            eval_hermite_f64(k0.time, k1.time, k0.value.z, k1.value.z, m.z, n.z, t),
            eval_hermite_f64(k0.time, k1.time, k0.value.w, k1.value.w, m.w, n.w, t),
        )
    }
    fn validate_hermite_segment(k0: &CurveKey<Self>, k1: &CurveKey<Self>) -> bool {
        let m = k0.out_tangent.unwrap_or(Self::ZERO);
        let n = k1.in_tangent.unwrap_or(Self::ZERO);
        validate_hermite_scalar_f32(k0.time, k1.time, k0.value.x, k1.value.x, m.x, n.x)
            && validate_hermite_scalar_f32(k0.time, k1.time, k0.value.y, k1.value.y, m.y, n.y)
            && validate_hermite_scalar_f32(k0.time, k1.time, k0.value.z, k1.value.z, m.z, n.z)
            && validate_hermite_scalar_f32(k0.time, k1.time, k0.value.w, k1.value.w, m.w, n.w)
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
            Self::new(catmull_rom_f32_val(p0.value, p1.value, p2.value, p3.value, t), p1.unit)
        } else {
            step(p1, p2, t)
        }
    }
    fn cubic_hermite(k0: &CurveKey<Self>, k1: &CurveKey<Self>, t: f32) -> Self {
        if k0.value.unit == k1.value.unit {
            let m = k0
                .out_tangent
                .filter(|x| x.unit == k0.value.unit)
                .map_or(0.0, |x| x.value);
            let n = k1
                .in_tangent
                .filter(|x| x.unit == k1.value.unit)
                .map_or(0.0, |x| x.value);
            Self::new(
                eval_hermite_f64(k0.time, k1.time, k0.value.value, k1.value.value, m, n, t),
                k0.value.unit,
            )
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
                Self::Float(catmull_rom_f64(*a, *b, *c, *d, t))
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
