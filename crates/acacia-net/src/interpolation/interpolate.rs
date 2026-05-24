//! Interpolation math.
//!
//! Two traits live here:
//!
//! - [`Interpolate`]: the math operations the runtime needs to blend two
//!   snapshots and to extrapolate beyond the last one. Impls ship for
//!   `f32`, `glam::Vec3`, and `glam::Quat` (the spec-mandated three).
//!   Users can implement it for their own types.
//!
//! - [`Interpolated`]: the **opt-in** trait a `Replicated` component
//!   implements to declare "smooth me, do not snap me". Without this
//!   marker, the replication apply path is the authoritative writer —
//!   the interpolation system ignores the type.
//!
//! Why two traits? `Interpolate` is the per-leaf-type math operation
//! (`lerp`, `slerp`). `Interpolated` is the *component-level* opt-in
//! that bundles a default `lerp_value` implementation, an extrapolation
//! step, and the type-id glue. Most components are products of leaves
//! (e.g. a transform = `Vec3 + Quat + Vec3`); the `Interpolated` impl
//! is the composition site.
//!
//! ## Default implementations
//!
//! For convenience, [`Interpolated`] has provided method bodies that
//! call out to a single `interpolate(&self, &other, t)` the user
//! supplies; impls of common types are also provided directly in this
//! module via `impl_interpolated_for_scalar!` style macros.

use glam::{Quat, Vec3};

/// Per-leaf math: linear / spherical interpolation and constant-velocity
/// extrapolation.
///
/// `lerp(a, b, t)`:
/// - `t = 0.0` returns `a` exactly (within float rounding).
/// - `t = 1.0` returns `b` exactly (within float rounding).
/// - For `Quat`, the implementation uses `slerp`, which is the
///   spherical analogue; the function name keeps the surface
///   uniform across types so generic code reads naturally.
///
/// `extrapolate(prev, curr, t)`:
/// - `t = 0.0` returns `curr`.
/// - `t = 1.0` returns `curr + (curr - prev)` for linear types.
/// - For `Quat`, returns `prev.inverse() * curr` rotated forward, i.e.
///   the same delta rotation applied a second time.
pub trait Interpolate: Clone {
    /// Smoothly blend between `a` and `b` by `t` in `[0.0, 1.0]`.
    fn lerp_value(a: &Self, b: &Self, t: f32) -> Self;

    /// Extrapolate past `curr` along the velocity inferred from
    /// `(prev, curr)`. `t = 0.0` returns `curr`; `t = 1.0` returns the
    /// projection one full `curr - prev` step beyond `curr`.
    fn extrapolate_value(prev: &Self, curr: &Self, t: f32) -> Self;
}

// ---------------------------------------------------------------------------
// Leaf impls
// ---------------------------------------------------------------------------

impl Interpolate for f32 {
    #[inline]
    fn lerp_value(a: &Self, b: &Self, t: f32) -> Self {
        // Standard precise lerp; endpoints are exact (`t == 0`/`1`).
        a * (1.0 - t) + b * t
    }

    #[inline]
    fn extrapolate_value(prev: &Self, curr: &Self, t: f32) -> Self {
        curr + (curr - prev) * t
    }
}

impl Interpolate for Vec3 {
    #[inline]
    fn lerp_value(a: &Self, b: &Self, t: f32) -> Self {
        a.lerp(*b, t)
    }

    #[inline]
    fn extrapolate_value(prev: &Self, curr: &Self, t: f32) -> Self {
        *curr + (*curr - *prev) * t
    }
}

impl Interpolate for Quat {
    #[inline]
    fn lerp_value(a: &Self, b: &Self, t: f32) -> Self {
        // slerp is the spherical analogue. `glam::Quat::slerp` already
        // handles the short-arc / sign convention and clamps `t` to a
        // safe range.
        a.slerp(*b, t)
    }

    #[inline]
    fn extrapolate_value(prev: &Self, curr: &Self, t: f32) -> Self {
        // Inferred delta rotation: `delta = curr * prev^-1`. Apply it
        // again, scaled by `t`. For `t = 1.0` this returns
        // `curr * (prev^-1 * curr)` -- one extra step of the same arc.
        // For small `t` we slerp from `curr` towards the projected point.
        let delta = *curr * prev.inverse();
        let target = delta * *curr;
        curr.slerp(target, t)
    }
}

// ---------------------------------------------------------------------------
// Component-level opt-in.
// ---------------------------------------------------------------------------

/// Opt-in marker: a [`Replicated`](crate::replication::Replicated)
/// component that should be **smoothed** by the interpolation system
/// rather than snapped on apply.
///
/// The trait is intentionally separate from `Replicated`: most
/// replicated state (e.g. `Health`) should snap, not smooth.
/// Implementors choose between two equivalent forms:
///
/// 1. Per-component blend: implement [`Interpolated::interpolate`] and
///    [`Interpolated::extrapolate`] directly, composing per-field math
///    from the [`Interpolate`] leaf impls.
/// 2. For single-leaf types (e.g. a `Vec3`-only newtype), the default
///    implementations delegate to [`Interpolate`] when the type itself
///    implements it.
///
/// The interpolation runtime calls `interpolate` to blend two
/// snapshots, and `extrapolate` to project past the most recent one
/// during the extrapolation window.
pub trait Interpolated: Clone + Send + Sync + 'static {
    /// Smoothly blend `a` (older snapshot) and `b` (newer snapshot) at
    /// `t in [0.0, 1.0]` along the time axis: `t = 0` returns `a`,
    /// `t = 1` returns `b`. Endpoints are exact within float rounding.
    fn interpolate(a: &Self, b: &Self, t: f32) -> Self;

    /// Extrapolate beyond `curr` along the velocity inferred from
    /// `(prev, curr)`. `t = 0` returns `curr`; `t = 1` returns one
    /// full step past `curr` using the inferred delta.
    fn extrapolate(prev: &Self, curr: &Self, t: f32) -> Self;
}

// ---------------------------------------------------------------------------
// Convenience: any type that already implements `Interpolate` also
// implements `Interpolated` (cannot be a blanket impl because of
// orphan rules and because we want to keep `Interpolated` an *opt-in*).
// Users compose their own; we provide explicit impls for the leaves.
// ---------------------------------------------------------------------------

impl Interpolated for f32 {
    #[inline]
    fn interpolate(a: &Self, b: &Self, t: f32) -> Self {
        Interpolate::lerp_value(a, b, t)
    }
    #[inline]
    fn extrapolate(prev: &Self, curr: &Self, t: f32) -> Self {
        Interpolate::extrapolate_value(prev, curr, t)
    }
}

impl Interpolated for Vec3 {
    #[inline]
    fn interpolate(a: &Self, b: &Self, t: f32) -> Self {
        Interpolate::lerp_value(a, b, t)
    }
    #[inline]
    fn extrapolate(prev: &Self, curr: &Self, t: f32) -> Self {
        Interpolate::extrapolate_value(prev, curr, t)
    }
}

impl Interpolated for Quat {
    #[inline]
    fn interpolate(a: &Self, b: &Self, t: f32) -> Self {
        Interpolate::lerp_value(a, b, t)
    }
    #[inline]
    fn extrapolate(prev: &Self, curr: &Self, t: f32) -> Self {
        Interpolate::extrapolate_value(prev, curr, t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    #[test]
    fn f32_lerp_midpoint() {
        let v = f32::lerp_value(&0.0, &10.0, 0.5);
        assert!((v - 5.0).abs() < 1e-6);
    }

    #[test]
    fn f32_lerp_endpoints_exact() {
        assert_eq!(f32::lerp_value(&-3.0, &7.0, 0.0), -3.0);
        assert_eq!(f32::lerp_value(&-3.0, &7.0, 1.0), 7.0);
    }

    #[test]
    fn f32_extrapolate_one_step() {
        // prev=0, curr=2, step=2 -> at t=1 -> 4.
        let v = f32::extrapolate_value(&0.0, &2.0, 1.0);
        assert!((v - 4.0).abs() < 1e-6);
    }

    #[test]
    fn vec3_lerp_midpoint() {
        let a = Vec3::new(0.0, 0.0, 0.0);
        let b = Vec3::new(10.0, 0.0, -4.0);
        let v = Vec3::lerp_value(&a, &b, 0.5);
        assert!((v - Vec3::new(5.0, 0.0, -2.0)).length() < 1e-5);
    }

    #[test]
    fn quat_slerp_half_pi() {
        // Endpoints exactly 180° apart: slerp direction is ambiguous
        // because the dot product is zero (or near zero due to fp
        // rounding in `from_rotation_y(PI)`). Either +PI/2 or -PI/2
        // is a valid midpoint of the 180° arc; we accept both. The
        // important invariant is that the result is *some* 90°
        // rotation around the y axis.
        let a = Quat::from_rotation_y(0.0);
        let b = Quat::from_rotation_y(PI);
        let mid = Quat::lerp_value(&a, &b, 0.5);
        let plus = Quat::from_rotation_y(PI / 2.0);
        let minus = Quat::from_rotation_y(-PI / 2.0);
        // Quaternions q and -q represent the same rotation; compare
        // |dot| > 0.999 (i.e. within ~2.5° in either direction).
        let d_plus = mid.dot(plus).abs();
        let d_minus = mid.dot(minus).abs();
        assert!(
            d_plus > 0.999 || d_minus > 0.999,
            "mid={mid:?}, neither +PI/2 nor -PI/2; |dot| = ({d_plus}, {d_minus})"
        );
    }

    #[test]
    fn quat_slerp_unambiguous_quarter_arc() {
        // A non-antipodal pair where the short arc is well-defined.
        // From identity to PI/2, midpoint is PI/4.
        let a = Quat::from_rotation_y(0.0);
        let b = Quat::from_rotation_y(PI / 2.0);
        let mid = Quat::lerp_value(&a, &b, 0.5);
        let expected = Quat::from_rotation_y(PI / 4.0);
        let dot = mid.dot(expected).abs();
        assert!(dot > 0.999, "dot={dot}, mid={mid:?}, expected={expected:?}");
    }
}
