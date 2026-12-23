#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

//! Canonical easing functions and keyed curves over [`acacia_value::Value`].
//!
//! [`Ease`] provides linear, the 30-function Penner set, damped-oscillation spring, parameterized
//! back/elastic, cubic-bezier (including CSS named presets), and stepped curves.
//! [`Curve<T>`] provides keyed interpolation (`Step`, `Linear`, `CubicSpline`, `CubicHermite`, and
//! per-key `Ease`), extrapolation before and after its keys, dynamic [`ValueCurve`] (`Curve<Value>`)
//! and optional custom/compressed curve storage backends. [`Spline2D`] and [`Spline3D`] are
//! paths through points, sampled by fraction or distance.

extern crate alloc;

#[cfg(test)]
extern crate std;

pub mod curve;
pub mod ease;
pub mod engine;
pub mod error;
mod segment;
pub mod spline;

pub use curve::{
    Curve, CurveBacking, CurveExtrapolation, CurveInterpolation, CurveKey, CurveKeyIter, CurveValue, MAX_CURVE_KEYS,
    ValueCurve, find_segment_by, sample_linear_pairs, step_index_by,
};
pub use ease::{Ease, EaseDirection, EaseWire, StepPosition};
pub use error::{CurveError, SplineError};
pub use spline::{
    Spline2D, Spline3D, SplineData, SplineNearest2D, SplineNearest3D, SplinePoint2D, SplinePoint3D, SplineTangentMode,
};

pub mod script;

#[cfg(test)]
mod tests;
