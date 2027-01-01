//! One cubic Bezier segment: the math every curve kind evaluates through.

use core::ops::{Add, Div, Mul, Sub};

use acacia_core::{Vector2, Vector3, Vector4};

/// The number a [`CubicSegment`] is evaluated in: `f32` or `f64`.
pub trait SegmentScalar: Copy + Add<Output = Self> + Sub<Output = Self> + Mul<Output = Self> {
    const ONE: Self;
    const THREE: Self;
    const SIX: Self;
}

impl SegmentScalar for f32 {
    const ONE: Self = 1.0;
    const THREE: Self = 3.0;
    const SIX: Self = 6.0;
}

impl SegmentScalar for f64 {
    const ONE: Self = 1.0;
    const THREE: Self = 3.0;
    const SIX: Self = 6.0;
}

/// A point a [`CubicSegment`] blends: a scalar or a vector over its [`SegmentScalar`].
pub trait SegmentPoint:
    Copy + Add<Output = Self> + Sub<Output = Self> + Mul<Self::Scalar, Output = Self> + Div<Self::Scalar, Output = Self>
{
    type Scalar: SegmentScalar;
}

impl SegmentPoint for f32 {
    type Scalar = f32;
}

impl SegmentPoint for f64 {
    type Scalar = f64;
}

impl SegmentPoint for Vector2 {
    type Scalar = f32;
}

impl SegmentPoint for Vector3 {
    type Scalar = f32;
}

impl SegmentPoint for Vector4 {
    type Scalar = f32;
}

/// The outgoing Bezier handle a uniform Catmull-Rom curve gives the point between
/// `previous` and `next`: a sixth of the step between its neighbours. The incoming handle
/// is its negation.
pub fn catmull_rom_handle<T: SegmentPoint>(previous: T, next: T) -> T {
    (next - previous) / T::Scalar::SIX
}

/// One cubic Bezier segment over the parameter `0..=1`: it starts at `points[0]`, ends at
/// `points[3]`, and `points[1]` and `points[2]` are its handles.
///
/// Hermite keys, Catmull-Rom neighbours and CSS cubic-bezier eases each build their four
/// control points and evaluate through this one segment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CubicSegment<T> {
    pub points: [T; 4],
}

impl<T: SegmentPoint> CubicSegment<T> {
    /// The segment through the four control points.
    pub const fn new(points: [T; 4]) -> Self {
        Self { points }
    }

    /// The cubic Hermite from `start` to `end`, leaving and arriving with the given
    /// velocities, measured per unit of the segment parameter.
    pub fn hermite(start: T, start_velocity: T, end: T, end_velocity: T) -> Self {
        let three = T::Scalar::THREE;
        Self::new([start, start + start_velocity / three, end - end_velocity / three, end])
    }

    /// The uniform Catmull-Rom segment from `start` to `end`, shaped by the points before
    /// and after them.
    pub fn catmull_rom(previous: T, start: T, end: T, next: T) -> Self {
        Self::new([
            start,
            start + catmull_rom_handle(previous, end),
            end - catmull_rom_handle(start, next),
            end,
        ])
    }

    /// The point at parameter `u`.
    pub fn value(&self, u: T::Scalar) -> T {
        let [p0, p1, p2, p3] = self.points;
        let three = T::Scalar::THREE;
        let s = T::Scalar::ONE - u;
        p0 * (s * s * s) + p1 * (three * s * s * u) + p2 * (three * s * u * u) + p3 * (u * u * u)
    }

    /// The two segments this one splits into at `u` (de Casteljau), which trace the same
    /// curve: the first from the start to the split point, the second from there to the end.
    pub fn split(&self, u: T::Scalar) -> (Self, Self) {
        let [p0, p1, p2, p3] = self.points;
        let s = T::Scalar::ONE - u;
        let lerp = |a: T, b: T| a * s + b * u;
        let (p01, p12, p23) = (lerp(p0, p1), lerp(p1, p2), lerp(p2, p3));
        let (p012, p123) = (lerp(p01, p12), lerp(p12, p23));
        let middle = lerp(p012, p123);
        (Self::new([p0, p01, p012, middle]), Self::new([middle, p123, p23, p3]))
    }

    /// The derivative of [`Self::value`] with respect to `u`.
    pub fn derivative(&self, u: T::Scalar) -> T {
        let [p0, p1, p2, p3] = self.points;
        let three = T::Scalar::THREE;
        let s = T::Scalar::ONE - u;
        (p1 - p0) * (three * s * s) + (p2 - p1) * (T::Scalar::SIX * s * u) + (p3 - p2) * (three * u * u)
    }

    /// The derivative of [`Self::derivative`] with respect to `u`.
    pub fn second_derivative(&self, u: T::Scalar) -> T {
        let [p0, p1, p2, p3] = self.points;
        let s = T::Scalar::ONE - u;
        ((p2 - p1) - (p1 - p0)) * (T::Scalar::SIX * s) + ((p3 - p2) - (p2 - p1)) * (T::Scalar::SIX * u)
    }

    /// The derivative of [`Self::second_derivative`], the same at every `u`.
    pub fn third_derivative(&self) -> T {
        let [p0, p1, p2, p3] = self.points;
        let three = T::Scalar::THREE;
        (p3 - p0 + (p1 - p2) * three) * T::Scalar::SIX
    }
}

impl<T: SegmentScalar + SegmentPoint<Scalar = T> + PartialEq + Default> CubicSegment<T> {
    /// How fast this scalar segment rises against the scalar segment `time` at `u`: the
    /// ratio of their derivatives. Where both pause together, the first higher derivatives
    /// that do not both vanish give it.
    pub(crate) fn slope_against(&self, time: &Self, u: T) -> T {
        let zero = T::default();
        let ratio = |dx: T, dy: T| (dx != zero || dy != zero).then(|| dy / dx);
        ratio(time.derivative(u), self.derivative(u))
            .or_else(|| ratio(time.second_derivative(u), self.second_derivative(u)))
            .unwrap_or_else(|| self.third_derivative() / time.third_derivative())
    }
}

impl CubicSegment<f32> {
    /// The parameter where this rising scalar segment reaches `target`: `0` at or below
    /// its start, `1` at or above its end.
    ///
    /// Newton steps refine the guess, with bisection when they stall. Eases and weighted
    /// keys use it to turn a time into the segment parameter.
    pub fn parameter_at(&self, target: f32) -> f32 {
        let start = self.points[0];
        let end = self.points[3];
        if target <= start {
            return 0.0;
        }
        if target >= end {
            return 1.0;
        }
        let span = end - start;
        let mut u = (target - start) / span;
        for _ in 0..8 {
            let miss = self.value(u) - target;
            if miss.abs() < 1e-6 * span {
                return u;
            }
            let slope = self.derivative(u);
            if slope.abs() < 1e-6 * span {
                break;
            }
            u = (u - miss / slope).clamp(0.0, 1.0);
        }

        if (self.value(u) - target).abs() > 1e-4 * span {
            let mut low = 0.0_f32;
            let mut high = 1.0_f32;
            for _ in 0..20 {
                u = (low + high) * 0.5;
                if self.value(u) < target {
                    low = u;
                } else {
                    high = u;
                }
            }
            u = (low + high) * 0.5;
        }
        u
    }
}

impl CubicSegment<f64> {
    /// The parameters strictly inside `0..1` where this scalar segment's derivative is zero,
    /// where it turns or pauses.
    pub fn turning_parameters(&self) -> impl Iterator<Item = f64> {
        let [p0, p1, p2, p3] = self.points;
        let (rise0, rise1, rise2) = (p1 - p0, p2 - p1, p3 - p2);
        let a = rise0 - 2.0 * rise1 + rise2;
        let b = 2.0 * (rise1 - rise0);
        let c = rise0;
        let discriminant = b * b - 4.0 * a * c;
        let roots = if discriminant < 0.0 {
            [None, None]
        } else {
            let q = -0.5 * (b + libm::copysign(libm::sqrt(discriminant), b));
            [Some(q / a), Some(c / q)]
        };
        roots.into_iter().flatten().filter(|u| *u > 0.0 && *u < 1.0)
    }
}
