//! Interpolation math.

use glam::Quat;

/// The blend of one value between two snapshots.
pub trait Interpolate {
    /// Blend from `a` to `b` by `t` in `[0.0, 1.0]`: `t = 0.0` returns `a` and
    /// `t = 1.0` returns `b`, within float rounding.
    fn lerp_value(a: &Self, b: &Self, t: f32) -> Self;
}

impl Interpolate for f32 {
    #[inline]
    fn lerp_value(a: &Self, b: &Self, t: f32) -> Self {
        // This form is exact at both endpoints, unlike `a + (b - a) * t`.
        a * (1.0 - t) + b * t
    }
}

impl Interpolate for Quat {
    #[inline]
    fn lerp_value(a: &Self, b: &Self, t: f32) -> Self {
        // `slerp` takes the short arc whichever sign the two quaternions have.
        a.slerp(*b, t)
    }
}

#[cfg(test)]
#[path = "../tests/interpolation/interpolate/mod.rs"]
mod tests;
