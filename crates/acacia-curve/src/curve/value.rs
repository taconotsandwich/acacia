use acacia_core::Color;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_value::{
    Length, blend_color, lerp_f32, lerp_f64, lerp_length, lerp_vec2, lerp_vec3, lerp_vec4, slerp_quat, step,
};
use glam::{Quat, Vec2, Vec3, Vec4};

use crate::segment::CubicSegment;
use crate::{CurveInterpolation, CurveKey};

mod dynamic;

/// Value types supported by [`crate::Curve::sample`].
pub trait CurveValue: Clone {
    /// How fast a value changes per unit of time: the value type itself for numbers, vectors
    /// and lengths, the angular velocity in radians for a rotation, and the change of the
    /// linear-light channels for a color.
    type Rate: Clone;

    /// Neutral fallback returned when sampling an empty curve.
    fn zero() -> Self;
    fn is_finite_value(&self) -> bool;
    fn step_value(a: &Self, b: &Self, t: f32) -> Self;
    fn lerp_value(a: &Self, b: &Self, t: f32) -> Self;
    fn catmull_rom(p0: &Self, p1: &Self, p2: &Self, p3: &Self, t: f32) -> Self;
    fn cubic_hermite(k0: &CurveKey<Self>, k1: &CurveKey<Self>, t: f32) -> Self;
    fn validate_hermite_segment(k0: &CurveKey<Self>, k1: &CurveKey<Self>) -> bool;
    /// How fast the segment from `k0` to `k1` changes at its fraction `t`, per unit of `t`,
    /// times `scale`. `neighbours` are the values before `k0` and after `k1` a `CubicSpline`
    /// segment bends through. A `Step` segment does not change.
    fn segment_rate(
        interpolation: CurveInterpolation,
        neighbours: [&Self; 2],
        k0: &CurveKey<Self>,
        k1: &CurveKey<Self>,
        t: f32,
        scale: f64,
    ) -> Self::Rate;
    /// `value` carried along `rate` for `time` units of time.
    fn advance(value: &Self, rate: &Self::Rate, time: f32) -> Self;
}

/// How far an unweighted Hermite handle reaches: a third of its segment.
const UNWEIGHTED: f32 = 1.0 / 3.0;

/// The handle weights of the segment from `k0` to `k1`: the fractions of its span the
/// handle leaving `k0` and the one arriving at `k1` reach, held in `0..=1`. `None` when
/// neither key weights the segment, which then reads as a plain Hermite at the key
/// fraction, with no time axis to solve.
fn segment_weights<T>(k0: &CurveKey<T>, k1: &CurveKey<T>) -> Option<[f32; 2]> {
    let usable = |weight: Option<f32>| {
        weight
            .filter(|weight| !weight.is_nan())
            .map(|weight| weight.clamp(0.0, 1.0))
    };
    match (usable(k0.out_weight), usable(k1.in_weight)) {
        (None, None) => None,
        (leaving, arriving) => Some([leaving.unwrap_or(UNWEIGHTED), arriving.unwrap_or(UNWEIGHTED)]),
    }
}

/// The time axis of a weighted segment over its key fraction, its handles reaching the
/// weights.
fn weighted_time([leaving, arriving]: [f32; 2]) -> CubicSegment<f32> {
    CubicSegment::new([0.0, leaving, 1.0 - arriving, 1.0])
}

/// One `f64` lane of a Hermite segment from `start` to `end`, leaving and arriving with
/// velocities per unit of the key fraction, its handles reaching `weights` of the segment.
fn hermite_lane(
    start: f64,
    start_velocity: f64,
    end: f64,
    end_velocity: f64,
    weights: Option<[f32; 2]>,
) -> CubicSegment<f64> {
    match weights {
        None => CubicSegment::hermite(start, start_velocity, end, end_velocity),
        Some([leaving, arriving]) => CubicSegment::new([
            start,
            start + start_velocity * f64::from(leaving),
            end - end_velocity * f64::from(arriving),
            end,
        ]),
    }
}

/// Where along the Hermite segment from `k0` to `k1` its key fraction `t` lies: `t`
/// itself, or the parameter at which a weighted segment's time axis reaches `t`.
fn hermite_parameter<T>(k0: &CurveKey<T>, k1: &CurveKey<T>, t: f32) -> f64 {
    f64::from(segment_weights(k0, k1).map_or(t, |weights| weighted_time(weights).parameter_at(t)))
}

/// How fast a Hermite lane changes per unit of its key fraction at `t`.
fn hermite_rate(segment: &CubicSegment<f64>, weights: Option<[f32; 2]>, t: f32) -> f64 {
    match weights {
        None => segment.derivative(f64::from(t)),
        Some(weights) => {
            let u = f64::from(weighted_time(weights).parameter_at(t));
            let [leaving, arriving] = weights.map(f64::from);
            segment.slope_against(&CubicSegment::new([0.0, leaving, 1.0 - arriving, 1.0]), u)
        }
    }
}

/// The `f64` Hermite segments of each lane between two keys whose values have `N` `f32`
/// lanes. Each tangent is per unit of time, so the span scales it into a velocity per
/// unit of the key fraction.
fn hermite_lanes<T: Copy, const N: usize>(
    k0: &CurveKey<T>,
    k1: &CurveKey<T>,
    zero: T,
    lanes: impl Fn(T) -> [f32; N],
) -> [CubicSegment<f64>; N] {
    let span = f64::from(k1.time) - f64::from(k0.time);
    let weights = segment_weights(k0, k1);
    let (start, end) = (lanes(k0.value), lanes(k1.value));
    let start_velocity = lanes(k0.out_tangent.unwrap_or(zero));
    let end_velocity = lanes(k1.in_tangent.unwrap_or(zero));
    core::array::from_fn(|lane| {
        hermite_lane(
            f64::from(start[lane]),
            span * f64::from(start_velocity[lane]),
            f64::from(end[lane]),
            span * f64::from(end_velocity[lane]),
            weights,
        )
    })
}

/// The Hermite segment between two scalar keys, evaluated in `f64`.
fn hermite_segment(k0: &CurveKey<f32>, k1: &CurveKey<f32>) -> CubicSegment<f64> {
    let [segment] = hermite_lanes(k0, k1, 0.0, |value| [value]);
    segment
}

/// How fast the Hermite segment between two scalar keys changes per unit of time at its
/// key fraction `t`.
pub(crate) fn hermite_slope(k0: &CurveKey<f32>, k1: &CurveKey<f32>, t: f32) -> f64 {
    let span = f64::from(k1.time) - f64::from(k0.time);
    hermite_rate(&hermite_segment(k0, k1), segment_weights(k0, k1), t) / span
}

/// The key fractions strictly inside the Hermite segment between two scalar keys where it
/// turns or pauses.
pub(crate) fn hermite_turning_fractions(k0: &CurveKey<f32>, k1: &CurveKey<f32>) -> impl Iterator<Item = f64> {
    let time = segment_weights(k0, k1)
        .map(|[leaving, arriving]| CubicSegment::new([0.0, f64::from(leaving), 1.0 - f64::from(arriving), 1.0]));
    let mut fractions = [None; 2];
    for (fraction, u) in fractions.iter_mut().zip(hermite_segment(k0, k1).turning_parameters()) {
        *fraction = Some(time.map_or(u, |time| time.value(u)));
    }
    fractions.into_iter().flatten()
}

/// The Hermite segment between two `f64` keys.
fn hermite_segment_f64(k0: &CurveKey<f64>, k1: &CurveKey<f64>) -> CubicSegment<f64> {
    let span = f64::from(k1.time) - f64::from(k0.time);
    hermite_lane(
        k0.value,
        span * k0.out_tangent.unwrap_or(0.0),
        k1.value,
        span * k1.in_tangent.unwrap_or(0.0),
        segment_weights(k0, k1),
    )
}

/// Each lane of the Hermite segment between two keys at key fraction `t`.
fn hermite_values<T: Copy, const N: usize>(
    k0: &CurveKey<T>,
    k1: &CurveKey<T>,
    zero: T,
    lanes: impl Fn(T) -> [f32; N],
    t: f32,
) -> [f32; N] {
    let u = hermite_parameter(k0, k1, t);
    hermite_lanes(k0, k1, zero, lanes).map(|segment| segment.value(u) as f32)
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

/// How fast each `f64` lane of the segment from `k0` to `k1` changes at fraction `t`, per
/// unit of `t`.
fn lane_rates<T: Copy, const N: usize>(
    interpolation: CurveInterpolation,
    [p0, p3]: [&T; 2],
    k0: &CurveKey<T>,
    k1: &CurveKey<T>,
    zero: T,
    lanes: impl Fn(T) -> [f32; N],
    t: f32,
) -> [f64; N] {
    let lane = |value: T| lanes(value).map(f64::from);
    let (start, end) = (lane(k0.value), lane(k1.value));
    match interpolation {
        CurveInterpolation::Step => [0.0; N],
        CurveInterpolation::Linear => core::array::from_fn(|i| end[i] - start[i]),
        CurveInterpolation::CubicSpline => {
            let (before, after) = (lane(*p0), lane(*p3));
            core::array::from_fn(|i| {
                CubicSegment::catmull_rom(before[i], start[i], end[i], after[i]).derivative(f64::from(t))
            })
        }
        CurveInterpolation::CubicHermite => {
            let weights = segment_weights(k0, k1);
            hermite_lanes(k0, k1, zero, &lanes).map(|segment| hermite_rate(&segment, weights, t))
        }
    }
}

/// The lanes of `rates` scaled into `f32`.
fn scaled<const N: usize>(rates: [f64; N], scale: f64) -> [f32; N] {
    rates.map(|rate| (rate * scale) as f32)
}

/// The shortest turn from `a` to `b` as a scaled axis, the arc `slerp_quat` travels. Rotations
/// `slerp_quat` steps between do not turn.
fn turn_between(a: Quat, b: Quat) -> Vec3 {
    let usable = |q: Quat| q.is_finite() && q.length_squared() > 1e-12;
    if !usable(a) || !usable(b) {
        return Vec3::ZERO;
    }
    let turn = b.normalize() * a.normalize().conjugate();
    let turn = if turn.w < 0.0 { -turn } else { turn };
    turn.to_scaled_axis()
}

/// A color key with its value and tangents in linear-light channels.
fn linear_key(key: &CurveKey<Color>) -> CurveKey<Vec4> {
    CurveKey {
        time: key.time,
        value: key.value.to_linear().to_glam(),
        in_tangent: key.in_tangent.map(Color::to_linear).to_glam(),
        out_tangent: key.out_tangent.map(Color::to_linear).to_glam(),
        in_weight: key.in_weight,
        out_weight: key.out_weight,
        ease: key.ease,
    }
}

/// A length key as a scalar in its own unit, dropping tangents in other units.
fn scalar_length_key(key: &CurveKey<Length>) -> CurveKey<f32> {
    let unit = key.value.unit;
    CurveKey {
        time: key.time,
        value: key.value.value,
        in_tangent: key.in_tangent.filter(|x| x.unit == unit).map(|x| x.value),
        out_tangent: key.out_tangent.filter(|x| x.unit == unit).map(|x| x.value),
        in_weight: key.in_weight,
        out_weight: key.out_weight,
        ease: key.ease,
    }
}

impl CurveValue for f32 {
    type Rate = Self;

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
        hermite_segment(k0, k1).value(hermite_parameter(k0, k1, t)) as f32
    }
    fn validate_hermite_segment(k0: &CurveKey<Self>, k1: &CurveKey<Self>) -> bool {
        hermite_lanes_fit([hermite_segment(k0, k1)])
    }
    fn segment_rate(
        interpolation: CurveInterpolation,
        neighbours: [&Self; 2],
        k0: &CurveKey<Self>,
        k1: &CurveKey<Self>,
        t: f32,
        scale: f64,
    ) -> Self {
        let [rate] = scaled(
            lane_rates(interpolation, neighbours, k0, k1, 0.0, |value| [value], t),
            scale,
        );
        rate
    }
    fn advance(value: &Self, rate: &Self, time: f32) -> Self {
        (f64::from(*value) + f64::from(*rate) * f64::from(time)) as f32
    }
}

impl CurveValue for f64 {
    type Rate = Self;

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
        hermite_segment_f64(k0, k1).value(hermite_parameter(k0, k1, t))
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
    fn segment_rate(
        interpolation: CurveInterpolation,
        [p0, p3]: [&Self; 2],
        k0: &CurveKey<Self>,
        k1: &CurveKey<Self>,
        t: f32,
        scale: f64,
    ) -> Self {
        scale
            * match interpolation {
                CurveInterpolation::Step => 0.0,
                CurveInterpolation::Linear => k1.value - k0.value,
                CurveInterpolation::CubicSpline => {
                    CubicSegment::catmull_rom(*p0, k0.value, k1.value, *p3).derivative(f64::from(t))
                }
                CurveInterpolation::CubicHermite => {
                    hermite_rate(&hermite_segment_f64(k0, k1), segment_weights(k0, k1), t)
                }
            }
    }
    fn advance(value: &Self, rate: &Self, time: f32) -> Self {
        value + rate * f64::from(time)
    }
}

impl CurveValue for Vec2 {
    type Rate = Self;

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
    fn segment_rate(
        interpolation: CurveInterpolation,
        neighbours: [&Self; 2],
        k0: &CurveKey<Self>,
        k1: &CurveKey<Self>,
        t: f32,
        scale: f64,
    ) -> Self {
        let rates = lane_rates(
            interpolation,
            neighbours,
            k0,
            k1,
            Self::ZERO,
            |value: Self| value.to_array(),
            t,
        );
        Self::from_array(scaled(rates, scale))
    }
    fn advance(value: &Self, rate: &Self, time: f32) -> Self {
        *value + *rate * time
    }
}

impl CurveValue for Vec3 {
    type Rate = Self;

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
    fn segment_rate(
        interpolation: CurveInterpolation,
        neighbours: [&Self; 2],
        k0: &CurveKey<Self>,
        k1: &CurveKey<Self>,
        t: f32,
        scale: f64,
    ) -> Self {
        let rates = lane_rates(
            interpolation,
            neighbours,
            k0,
            k1,
            Self::ZERO,
            |value: Self| value.to_array(),
            t,
        );
        Self::from_array(scaled(rates, scale))
    }
    fn advance(value: &Self, rate: &Self, time: f32) -> Self {
        *value + *rate * time
    }
}

impl CurveValue for Vec4 {
    type Rate = Self;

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
    fn segment_rate(
        interpolation: CurveInterpolation,
        neighbours: [&Self; 2],
        k0: &CurveKey<Self>,
        k1: &CurveKey<Self>,
        t: f32,
        scale: f64,
    ) -> Self {
        let rates = lane_rates(
            interpolation,
            neighbours,
            k0,
            k1,
            Self::ZERO,
            |value: Self| value.to_array(),
            t,
        );
        Self::from_array(scaled(rates, scale))
    }
    fn advance(value: &Self, rate: &Self, time: f32) -> Self {
        *value + *rate * time
    }
}

impl CurveValue for Quat {
    type Rate = Vec3;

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
    fn segment_rate(
        interpolation: CurveInterpolation,
        _neighbours: [&Self; 2],
        k0: &CurveKey<Self>,
        k1: &CurveKey<Self>,
        _t: f32,
        scale: f64,
    ) -> Vec3 {
        if interpolation == CurveInterpolation::Step {
            return Vec3::ZERO;
        }
        Vec3::from_array(scaled(
            turn_between(k0.value, k1.value).to_array().map(f64::from),
            scale,
        ))
    }
    fn advance(value: &Self, rate: &Vec3, time: f32) -> Self {
        Self::from_scaled_axis(*rate * time) * *value
    }
}

impl CurveValue for Color {
    type Rate = Vec4;

    fn zero() -> Self {
        Self::CLEAR
    }
    fn is_finite_value(&self) -> bool {
        [self.r(), self.g(), self.b(), self.a()].into_iter().all(f32::is_finite)
    }
    fn step_value(a: &Self, b: &Self, t: f32) -> Self {
        step(a, b, t)
    }
    fn lerp_value(a: &Self, b: &Self, t: f32) -> Self {
        blend_color(*a, *b, t)
    }
    fn catmull_rom(p0: &Self, p1: &Self, p2: &Self, p3: &Self, t: f32) -> Self {
        let blended = Vec4::catmull_rom(
            &p0.to_linear().to_glam(),
            &p1.to_linear().to_glam(),
            &p2.to_linear().to_glam(),
            &p3.to_linear().to_glam(),
            t,
        );
        Self::from_linear(blended.to_script())
    }
    fn cubic_hermite(k0: &CurveKey<Self>, k1: &CurveKey<Self>, t: f32) -> Self {
        Self::from_linear(Vec4::cubic_hermite(&linear_key(k0), &linear_key(k1), t).to_script())
    }
    fn validate_hermite_segment(k0: &CurveKey<Self>, k1: &CurveKey<Self>) -> bool {
        k0.value.is_finite_value() && k1.value.is_finite_value()
    }
    fn segment_rate(
        interpolation: CurveInterpolation,
        [p0, p3]: [&Self; 2],
        k0: &CurveKey<Self>,
        k1: &CurveKey<Self>,
        t: f32,
        scale: f64,
    ) -> Vec4 {
        let neighbours = [&p0.to_linear().to_glam(), &p3.to_linear().to_glam()];
        Vec4::segment_rate(interpolation, neighbours, &linear_key(k0), &linear_key(k1), t, scale)
    }
    fn advance(value: &Self, rate: &Vec4, time: f32) -> Self {
        let change = *rate * time;
        if change == Vec4::ZERO {
            return *value;
        }
        Self::from_linear(value.to_linear() + change.to_script())
    }
}

impl CurveValue for Length {
    type Rate = Self;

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
            let value = hermite_segment(&scalar_length_key(k0), &scalar_length_key(k1)).value(f64::from(t));
            Self::new(value as f32, k0.value.unit)
        } else {
            step(&k0.value, &k1.value, t)
        }
    }
    fn validate_hermite_segment(k0: &CurveKey<Self>, k1: &CurveKey<Self>) -> bool {
        k0.value.is_finite() && k1.value.is_finite()
    }
    fn segment_rate(
        interpolation: CurveInterpolation,
        [p0, p3]: [&Self; 2],
        k0: &CurveKey<Self>,
        k1: &CurveKey<Self>,
        t: f32,
        scale: f64,
    ) -> Self {
        let unit = k0.value.unit;
        let one_unit = match interpolation {
            CurveInterpolation::CubicSpline => [p0, p3, &k1.value].into_iter().all(|length| length.unit == unit),
            _ => k1.value.unit == unit,
        };
        if !one_unit {
            return Self::new(0.0, unit);
        }
        let neighbours = [&p0.value, &p3.value];
        let (k0, k1) = (scalar_length_key(k0), scalar_length_key(k1));
        let [rate] = scaled(
            lane_rates(interpolation, neighbours, &k0, &k1, 0.0, |value| [value], t),
            scale,
        );
        Self::new(rate, unit)
    }
    fn advance(value: &Self, rate: &Self, time: f32) -> Self {
        if rate.unit != value.unit {
            return *value;
        }
        Self::new(f32::advance(&value.value, &rate.value, time), value.unit)
    }
}
