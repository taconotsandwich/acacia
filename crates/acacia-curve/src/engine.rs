//! Engine-facing compressed curve backing, wire conversions, and easing
//! analysis helpers that sit outside the game script API.

use alloc::sync::Arc;
use alloc::vec::Vec;

use crate::curve::{Curve, CurveBacking, CurveInterpolation, CurveValue};
use crate::ease::{Ease, EaseDirection, EaseWire, StepPosition};
use crate::error::CurveError;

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

/// Decode an [`EaseDirection`] from its raw wire byte.
pub const fn ease_direction_from_u8(raw: u8) -> Option<EaseDirection> {
    EaseDirection::from_u8_internal(raw)
}

/// Decode a [`StepPosition`] from its raw wire byte.
pub const fn step_position_from_u8(raw: u8) -> Option<StepPosition> {
    StepPosition::from_u8_internal(raw)
}
