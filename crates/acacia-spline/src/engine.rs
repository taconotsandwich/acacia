//! Engine-facing spline helpers outside the game script API: the point limit, the tangent
//! mode's wire byte, the segments the sampling reads, and the node registration and
//! point table codec.

use acacia_core::Vector2;
use acacia_curve::engine::CubicSegment;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub use crate::node::install_splines;
#[cfg(feature = "dimension-3d")]
pub use crate::node::register_spline3d_node_descriptor;
#[cfg(feature = "dimension-2d")]
pub use crate::node::{
    decode_spline_point2d, encode_spline_point2d, register_spline2d_node_descriptor, spline_point2d_fields,
};
pub use crate::path::MAX_SPLINE_POINTS;
use crate::{Spline2D, SplineTangentMode};

/// Decode a [`SplineTangentMode`] from its raw wire byte.
pub const fn spline_tangent_mode_from_u8(raw: u8) -> Option<SplineTangentMode> {
    SplineTangentMode::from_u8_internal(raw)
}

/// The segment that `fraction` falls in on a spline of `point_count` points, and the
/// parameter inside it, as the spline's own sampling reads it; `None` without a segment.
/// [`Spline2D::split`] inserts its point right after that segment's start.
pub fn spline_segment_at(point_count: usize, closed: bool, fraction: f32) -> Option<(usize, f32)> {
    crate::path::locate(point_count, closed, fraction)
}

/// The Bezier segment `spline` runs along from its point `segment` to the next, with the
/// handles the two points' tangent modes give them; `None` past its segments. A follower
/// that samples a segment at its own parameters reads the curve the spline samples.
pub fn spline2d_segment(spline: &Spline2D, segment: usize) -> Option<CubicSegment<Vector2>> {
    spline.segment_internal(segment)
}
