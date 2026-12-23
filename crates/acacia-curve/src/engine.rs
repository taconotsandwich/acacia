//! Engine-facing compressed curve backing, wire conversions, and easing
//! analysis helpers that sit outside the game script API.

use alloc::sync::Arc;
use alloc::vec::Vec;

pub use crate::curve::sampling::{CurveKeySource, sample_keys, sample_keys_derivative, wrap_time};
use crate::curve::{Curve, CurveBacking, CurveExtrapolation, CurveInterpolation, CurveKey, CurveValue};
use crate::ease::{Ease, EaseDirection, EaseWire, StepPosition};
use crate::error::CurveError;
pub use crate::segment::{CubicSegment, SegmentPoint, SegmentScalar};
pub use crate::spline::MAX_SPLINE_POINTS;
use crate::spline::SplineTangentMode;

/// Construct a [`Curve`] backed by an immutable compressed or external key store.
pub fn curve_from_compressed<T>(backing: Arc<dyn CurveBacking<T>>, interpolation: CurveInterpolation) -> Curve<T> {
    Curve::from_compressed_internal(backing, interpolation)
}

/// Whether `curve` uses compressed or external key storage.
pub fn curve_is_compressed<T>(curve: &Curve<T>) -> bool {
    curve.is_compressed_internal()
}

/// Borrow the compressed key backing of `curve`, if any.
pub fn curve_compressed_backing<T>(curve: &Curve<T>) -> Option<&dyn CurveBacking<T>> {
    curve.compressed_backing_internal()
}

/// Validate that `curve` is stored losslessly and satisfies normalized `[0, 1]` bounds.
pub fn curve_validate_normalized<T: CurveValue>(curve: &Curve<T>) -> Result<(), CurveError> {
    curve.validate_normalized_internal()
}

/// Decode a [`CurveInterpolation`] from its raw wire byte.
pub const fn curve_interpolation_from_u8(raw: u8) -> Option<CurveInterpolation> {
    CurveInterpolation::from_u8_internal(raw)
}

/// Decode a [`CurveExtrapolation`] from its raw wire byte.
pub const fn curve_extrapolation_from_u8(raw: u8) -> Option<CurveExtrapolation> {
    CurveExtrapolation::from_u8_internal(raw)
}

/// Encode `ease` into its fixed 20-byte [`EaseWire`] form.
pub const fn ease_to_wire(ease: Ease) -> EaseWire {
    ease.to_wire_internal()
}

/// Decode and validate an [`Ease`] from its [`EaseWire`] form.
pub fn ease_from_wire(wire: EaseWire) -> Result<Ease, CurveError> {
    Ease::from_wire_internal(wire)
}

/// Append critical-point times of `ease` into `points` for adaptive sampling.
pub fn ease_push_critical_points(ease: Ease, points: &mut Vec<f64>) -> Result<(), CurveError> {
    ease.push_critical_points_internal(points)
}

/// How fast the `CubicHermite` segment between two scalar keys changes per unit of time
/// at its key fraction `fraction`, through the keys' handle weights.
pub fn hermite_slope(k0: &CurveKey<f32>, k1: &CurveKey<f32>, fraction: f32) -> f64 {
    crate::curve::hermite_slope(k0, k1, fraction)
}

/// Append the times where a lossless scalar curve may change direction: each key but the
/// last, and the turning points inside each `CubicHermite` segment.
pub fn curve_push_critical_points(curve: &Curve<f32>, points: &mut Vec<f64>) {
    let Some(keys) = curve.as_keys() else {
        return;
    };
    for pair in keys.windows(2) {
        let start = f64::from(pair[0].time);
        points.push(start);
        if curve.interpolation == CurveInterpolation::CubicHermite {
            let span = f64::from(pair[1].time) - start;
            points.extend(
                crate::curve::hermite_turning_fractions(&pair[0], &pair[1]).map(|fraction| start + fraction * span),
            );
        }
    }
}

/// Decode an [`EaseDirection`] from its raw wire byte.
pub const fn ease_direction_from_u8(raw: u8) -> Option<EaseDirection> {
    EaseDirection::from_u8_internal(raw)
}

/// Decode a [`StepPosition`] from its raw wire byte.
pub const fn step_position_from_u8(raw: u8) -> Option<StepPosition> {
    StepPosition::from_u8_internal(raw)
}

/// Decode a [`SplineTangentMode`] from its raw wire byte.
pub const fn spline_tangent_mode_from_u8(raw: u8) -> Option<SplineTangentMode> {
    SplineTangentMode::from_u8_internal(raw)
}

/// The segment that `fraction` falls in on a spline of `point_count` points, and the
/// parameter inside it, as the spline's own sampling reads it; `None` without a segment.
/// [`crate::Spline2D::split`] inserts its point right after that segment's start.
pub fn spline_segment_at(point_count: usize, closed: bool, fraction: f32) -> Option<(usize, f32)> {
    crate::spline::locate(point_count, closed, fraction)
}

/// The Bezier segment `spline` runs along from its point `segment` to the next, with the
/// handles the two points' tangent modes give them; `None` past its segments. A follower
/// that samples a segment at its own parameters reads the curve the spline samples.
pub fn spline2d_segment(spline: &crate::Spline2D, segment: usize) -> Option<CubicSegment<glam::Vec2>> {
    spline.segment_internal(segment)
}
