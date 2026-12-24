#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

//! Splines: chains of cubic Bezier segments through points that each carry a position,
//! in and out tangents and a tangent mode, open or closed, sampled by fraction or by
//! distance. [`Spline2D`] and [`Spline3D`] are also the components a node carries to hold
//! a path that other components follow.
//!
//! A fraction runs from `0` at the first point to `1` at the end of the last segment, and
//! every segment takes an equal share of it: segment `i` of `n` covers `i / n` to
//! `(i + 1) / n`. A distance runs along the curve itself. Both clamp to the ends of an
//! open spline and wrap around a closed one.

extern crate alloc;

#[cfg(test)]
extern crate std;

mod data;
mod error;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod node;
mod path;
mod point;
mod spline2d;
mod spline3d;

pub mod engine;
pub mod script;

pub use data::SplineData;
pub use error::SplineError;
pub use point::{SplinePoint2D, SplinePoint3D, SplineTangentMode};
pub use spline2d::{Spline2D, SplineNearest2D};
pub use spline3d::{Spline3D, SplineNearest3D};

#[cfg(test)]
mod tests;
