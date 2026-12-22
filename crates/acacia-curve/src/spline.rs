//! Splines: chains of cubic Bezier segments through points that each carry a position,
//! in and out tangents and a tangent mode, open or closed, sampled by fraction or by
//! distance.
//!
//! A fraction runs from `0` at the first point to `1` at the end of the last segment, and
//! every segment takes an equal share of it: segment `i` of `n` covers `i / n` to
//! `(i + 1) / n`. A distance runs along the curve itself. Both clamp to the ends of an
//! open spline and wrap around a closed one.

mod data;
mod path;
mod point;
mod spline2d;
mod spline3d;

pub use data::SplineData;
pub use point::{SplinePoint2D, SplinePoint3D, SplineTangentMode};
pub use spline2d::{Spline2D, SplineNearest2D};
pub use spline3d::{Spline3D, SplineNearest3D};

pub(crate) use path::locate;

/// The most points a spline holds.
pub const MAX_SPLINE_POINTS: usize = 1 << 16;
