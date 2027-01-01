//! Engine-facing compressed curve backing, wire conversions, easing
//! analysis helpers and the reading of the `FloatCurve` asset, all outside
//! the game script API.

use alloc::sync::Arc;
use alloc::vec::Vec;

use crate::asset::FloatCurve;
pub use crate::curve::sampling::{CurveKeySource, CurveSegmentHint, sample_keys, sample_keys_derivative, wrap_time};
use crate::curve::{Curve, CurveBacking, CurveExtrapolation, CurveInterpolation, CurveKey, CurveValue};
use crate::ease::{Ease, EaseDirection, EaseWire, StepPosition};
use crate::error::CurveError;
pub use crate::segment::{CubicSegment, SegmentPoint, SegmentScalar, catmull_rom_handle};

/// Construct a [`Curve`] backed by an immutable compressed or external key store.
pub fn curve_from_compressed<T>(backing: Arc<dyn CurveBacking<T>>, interpolation: CurveInterpolation) -> Curve<T> {
    Curve::from_compressed_internal(backing, interpolation)
}

/// A [`Curve`] through keys an importer, a codec or an editor view took from elsewhere,
/// sorted by time but without the checks of [`Curve::new`]: keys that share a time are
/// kept, and sampling stays total.
pub fn curve_from_unchecked_keys<T>(keys: Vec<CurveKey<T>>, interpolation: CurveInterpolation) -> Curve<T> {
    Curve::from_unchecked_keys_internal(keys, interpolation)
}

/// Borrow the keys of a losslessly stored `curve`, or `None` when its storage is compressed.
pub fn curve_lossless_keys<T>(curve: &Curve<T>) -> Option<&[CurveKey<T>]> {
    curve.lossless_keys_internal()
}

/// Whether `curve` uses compressed or external key storage.
pub fn curve_is_compressed<T>(curve: &Curve<T>) -> bool {
    curve.is_compressed_internal()
}

/// Borrow the compressed key backing of `curve`, if any.
pub fn curve_compressed_backing<T>(curve: &Curve<T>) -> Option<&dyn CurveBacking<T>> {
    curve.compressed_backing_internal()
}

/// Evaluate `curve` at `time` as [`Curve::sample`] does, bit for bit, without searching its
/// keys when `time` falls in the segment `hint` remembers or in one beside it. `hint` then
/// remembers the segment this read found.
pub fn curve_sample_near<T: CurveValue>(curve: &Curve<T>, time: f32, hint: &mut CurveSegmentHint) -> T {
    curve.sample_near_internal(time, hint)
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
    let Some(keys) = curve.lossless_keys_internal() else {
        return;
    };
    for pair in keys.windows(2) {
        let start = f64::from(pair[0].time);
        points.push(start);
        if curve.interpolation() == CurveInterpolation::CubicHermite {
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

/// Read a [`FloatCurve`] from its saved document, as the asset loader does:
/// the document names the asset's type and schema, a curve with keys passes
/// [`Curve::new`], and no key has both an ease and a tangent.
pub fn read_float_curve<'de, D: serde::Deserializer<'de>>(document: D) -> Result<FloatCurve, D::Error> {
    FloatCurve::read(document)
}
