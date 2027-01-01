//! Corner sprites: the axis-aligned quads that replace sharp joints.

use acacia_core::Rect;
use acacia_core::engine::ToGlam;
use glam::Vec2;

use super::mesh::{FlatOutline, FrameLookup, SpriteFrame, outer_normal};
use super::profile::{ShapeCornerKind, ShapeProfile};

/// A corner sprite placed at one point of the outline.
#[derive(Debug, Clone, Copy)]
pub(super) struct PlacedCorner {
    pub frame: SpriteFrame,
    /// The quad in local space; the runs on both sides stop at its edges.
    pub quad: Rect,
}

/// The corner placed at each point of the outline, indexed by point. A
/// corner goes at an interior point with its corner flag set when the turn
/// there exceeds `threshold` degrees and the profile has a loaded sprite for
/// the corner's kind.
pub(super) fn place_corners(
    outline: &FlatOutline,
    threshold: f32,
    profile: &ShapeProfile,
    frame: &FrameLookup<'_>,
) -> Vec<Option<PlacedCorner>> {
    let mut corners = vec![None; outline.points.len()];
    if profile.corners.is_empty() {
        return corners;
    }
    for (incoming, segment) in outline.segments.iter().enumerate() {
        let Some(outgoing) = outline.next(incoming) else {
            continue;
        };
        let point_index = outline.end_point(incoming);
        let point = &outline.points[point_index];
        if !point.style.corner || point.style.height <= 0.0 {
            continue;
        }
        let (Some(d_in), Some(d_out)) = (segment.last_direction(), outline.segments[outgoing].first_direction()) else {
            continue;
        };
        let cross = d_in.perp_dot(d_out);
        let turn = cross.atan2(d_in.dot(d_out)).abs().to_degrees();
        if turn <= threshold {
            continue;
        }
        // A convex turn bends toward the inside: left on a counterclockwise
        // closed outline, right on an open one, whose inside lies below.
        let convex = if outline.closed { cross > 0.0 } else { cross < 0.0 };
        let bisector = outer_normal(d_in, outline.closed) + outer_normal(d_out, outline.closed);
        let kind = corner_kind(convex, bisector);
        let Some(frame) = profile.corner_sprite(kind).and_then(frame) else {
            continue;
        };
        let size = frame.size * point.style.height;
        let min = point.position - frame.pivot * size;
        corners[point_index] = Some(PlacedCorner {
            frame,
            quad: acacia_core::engine::rect_between(min, min + size),
        });
    }
    corners
}

/// Outer for a convex turn, Inner for a concave one, in the quadrant of the
/// bisector of the two outer normals.
fn corner_kind(convex: bool, bisector: Vec2) -> ShapeCornerKind {
    let top = bisector.y >= 0.0;
    let right = bisector.x >= 0.0;
    match (convex, top, right) {
        (true, true, false) => ShapeCornerKind::OuterTopLeft,
        (true, true, true) => ShapeCornerKind::OuterTopRight,
        (true, false, false) => ShapeCornerKind::OuterBottomLeft,
        (true, false, true) => ShapeCornerKind::OuterBottomRight,
        (false, true, false) => ShapeCornerKind::InnerTopLeft,
        (false, true, true) => ShapeCornerKind::InnerTopRight,
        (false, false, false) => ShapeCornerKind::InnerBottomLeft,
        (false, false, true) => ShapeCornerKind::InnerBottomRight,
    }
}

/// Whether `p` lies in `rect`, edges included.
pub(super) fn contains(rect: Rect, p: Vec2) -> bool {
    rect.min().x <= p.x && p.x <= rect.max().x && rect.min().y <= p.y && p.y <= rect.max().y
}

/// Where the segment from `a`, inside `rect`, to `b` leaves it, as a
/// parameter in `[0, 1)`; `None` when `b` is inside too.
pub(super) fn exit_parameter(a: Vec2, b: Vec2, rect: Rect) -> Option<f32> {
    let d = b - a;
    let mut exit = f32::INFINITY;
    for axis in 0..2 {
        if d[axis] > 0.0 {
            exit = exit.min((rect.max().to_glam()[axis] - a[axis]) / d[axis]);
        } else if d[axis] < 0.0 {
            exit = exit.min((rect.min().to_glam()[axis] - a[axis]) / d[axis]);
        }
    }
    (exit < 1.0).then_some(exit.max(0.0))
}
