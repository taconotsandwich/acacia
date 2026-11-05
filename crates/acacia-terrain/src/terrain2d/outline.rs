//! Pure geometry of a shape's outline: evaluating, flattening, splitting and
//! hit-testing the cubic Bezier chain a list of [`ShapePoint`]s describes.
//!
//! A segment whose two ends are both [`ShapeTangentMode::Linear`] is a
//! straight side and flattens to its end point only; any other segment
//! flattens to `detail` uniform-parameter samples. Closed outlines are
//! returned counterclockwise; open ones keep the points' direction.

use std::borrow::Cow;

use glam::Vec2;

use super::points::{ShapePoint, ShapeTangentMode, segment_count};

/// The fewest samples a curved segment flattens to.
pub const MIN_DETAIL: u32 = 1;
/// The most samples a curved segment flattens to.
pub const MAX_DETAIL: u32 = 64;

/// The closest place on an outline to a query position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutlineNearest {
    /// The segment index, in the caller's point order.
    pub segment: usize,
    /// The curve parameter on that segment, in `[0, 1]`.
    pub t: f32,
    /// The distance from the query position to the outline.
    pub distance: f32,
}

/// Flattens the shape into `results` (cleared first). Closed outlines are
/// made counterclockwise by signed area and start at the first point; the
/// closing segment is implicit, so the first point is not repeated. Too few
/// points (3 closed, 2 open) give an empty outline.
pub fn compute(points: &[ShapePoint], open_ended: bool, detail: u32, results: &mut Vec<Vec2>) {
    results.clear();
    let points = normalize_winding(points, open_ended, detail);
    flatten(&points, open_ended, detail, results);
}

/// The position on segment `segment` at curve parameter `t` (clamped to
/// `[0, 1]`), or `None` when the points have no such segment.
pub fn evaluate(points: &[ShapePoint], open_ended: bool, segment: usize, t: f32) -> Option<Vec2> {
    if segment >= segment_count(points.len(), open_ended) {
        return None;
    }
    let (start, end) = segment_ends(points, segment);
    let t = t.clamp(0.0, 1.0);
    Some(if is_straight(start, end) {
        start.position.lerp(end.position, t)
    } else {
        bezier(start, end, t)
    })
}

/// The closest place on the outline to `position`, with the segment index
/// in the caller's point order, or `None` when the points draw nothing.
/// Curved segments are measured against their `detail` samples.
pub fn find_nearest(
    points: &[ShapePoint],
    open_ended: bool,
    detail: u32,
    position: Vec2,
) -> Option<OutlineNearest> {
    let detail = clamp_detail(detail);
    let mut best: Option<OutlineNearest> = None;
    for segment in 0..segment_count(points.len(), open_ended) {
        let (start, end) = segment_ends(points, segment);
        let steps = if is_straight(start, end) { 1 } else { detail };
        let mut previous = start.position;
        for step in 1..=steps {
            let t1 = step as f32 / steps as f32;
            let next = bezier(start, end, t1);
            let chord = next - previous;
            let length_squared = chord.length_squared();
            let u = if length_squared > 0.0 {
                ((position - previous).dot(chord) / length_squared).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let distance = position.distance(previous + chord * u);
            if best.is_none_or(|best| distance < best.distance) {
                let t0 = (step - 1) as f32 / steps as f32;
                best = Some(OutlineNearest {
                    segment,
                    t: t0 + (t1 - t0) * u,
                    distance,
                });
            }
            previous = next;
        }
    }
    best
}

/// Splits the segment from `start` to `end` at curve parameter `t` (clamped
/// to `[0, 1]`) without changing its shape. Returns the updated start point,
/// the inserted point and the updated end point. A straight segment inserts
/// a linear point on the chord; a curved one inserts a continuous point.
pub fn split(start: ShapePoint, end: ShapePoint, t: f32) -> (ShapePoint, ShapePoint, ShapePoint) {
    let t = t.clamp(0.0, 1.0);
    let height = start.height + (end.height - start.height) * t;
    if is_straight(&start, &end) {
        let inserted = ShapePoint {
            position: start.position.lerp(end.position, t),
            height,
            sprite_variant: start.sprite_variant,
            ..ShapePoint::default()
        };
        return (start, inserted, end);
    }
    // de Casteljau on the segment's four control points.
    let p0 = start.position;
    let p1 = start.out_control();
    let p2 = end.in_control();
    let p3 = end.position;
    let p01 = p0.lerp(p1, t);
    let p12 = p1.lerp(p2, t);
    let p23 = p2.lerp(p3, t);
    let p012 = p01.lerp(p12, t);
    let p123 = p12.lerp(p23, t);
    let mid = p012.lerp(p123, t);
    let new_start = ShapePoint {
        right_tangent: p01 - p0,
        ..start
    };
    let inserted = ShapePoint {
        position: mid,
        left_tangent: p012 - mid,
        right_tangent: p123 - mid,
        mode: ShapeTangentMode::Continuous,
        height,
        sprite_variant: start.sprite_variant,
        corner: true,
    };
    let new_end = ShapePoint {
        left_tangent: p23 - p3,
        ..end
    };
    (new_start, inserted, new_end)
}

/// Whether a closed outline winds clockwise (negative signed area).
pub fn is_clockwise(outline: &[Vec2]) -> bool {
    signed_area(outline) < 0.0
}

/// Signed shoelace area of a closed outline: positive when counterclockwise.
pub fn signed_area(outline: &[Vec2]) -> f32 {
    let Some(&last) = outline.last() else {
        return 0.0;
    };
    let mut previous = last;
    let mut twice = 0.0;
    for &point in outline {
        twice += previous.perp_dot(point);
        previous = point;
    }
    twice * 0.5
}

/// The points in counterclockwise order for a closed shape: when the
/// flattened outline winds clockwise, the chain is reversed (keeping the
/// first point first) and each point's tangents swap sides, which traces the
/// same curve the other way round. Open shapes are returned unchanged.
pub(crate) fn normalize_winding(
    points: &[ShapePoint],
    open_ended: bool,
    detail: u32,
) -> Cow<'_, [ShapePoint]> {
    if open_ended || segment_count(points.len(), open_ended) == 0 {
        return Cow::Borrowed(points);
    }
    let mut outline = Vec::new();
    flatten(points, open_ended, detail, &mut outline);
    if !is_clockwise(&outline) {
        return Cow::Borrowed(points);
    }
    let mut reversed = Vec::with_capacity(points.len());
    reversed.push(points[0].reversed());
    reversed.extend(points[1..].iter().rev().map(ShapePoint::reversed));
    Cow::Owned(reversed)
}

/// Appends the flattened chain in the points' own order: the first point,
/// then each segment's samples up to its end point. A closed chain stops
/// before repeating the first point.
pub(crate) fn flatten(points: &[ShapePoint], open_ended: bool, detail: u32, out: &mut Vec<Vec2>) {
    let segments = segment_count(points.len(), open_ended);
    if segments == 0 {
        return;
    }
    let detail = clamp_detail(detail);
    out.push(points[0].position);
    for segment in 0..segments {
        let (start, end) = segment_ends(points, segment);
        let closing = !open_ended && segment + 1 == segments;
        if is_straight(start, end) {
            if !closing {
                out.push(end.position);
            }
            continue;
        }
        let samples = if closing { detail - 1 } else { detail };
        out.extend((1..=samples).map(|step| bezier(start, end, step as f32 / detail as f32)));
    }
}

/// The detail a caller asked for, within [`MIN_DETAIL`]..=[`MAX_DETAIL`].
pub(crate) fn clamp_detail(detail: u32) -> u32 {
    detail.clamp(MIN_DETAIL, MAX_DETAIL)
}

/// Whether the segment between two points is a straight side.
pub(crate) fn is_straight(start: &ShapePoint, end: &ShapePoint) -> bool {
    start.mode == ShapeTangentMode::Linear && end.mode == ShapeTangentMode::Linear
}

/// The two end points of segment `segment`; the last segment of a closed
/// chain ends at the first point.
pub(crate) fn segment_ends(points: &[ShapePoint], segment: usize) -> (&ShapePoint, &ShapePoint) {
    (&points[segment], &points[(segment + 1) % points.len()])
}

/// The cubic Bezier between two points at parameter `t`.
pub(crate) fn bezier(start: &ShapePoint, end: &ShapePoint, t: f32) -> Vec2 {
    let p0 = start.position;
    let p1 = start.out_control();
    let p2 = end.in_control();
    let p3 = end.position;
    let s = 1.0 - t;
    p0 * (s * s * s) + p1 * (3.0 * s * s * t) + p2 * (3.0 * s * t * t) + p3 * (t * t * t)
}

#[cfg(test)]
#[path = "../tests/terrain2d_outline/mod.rs"]
mod tests;
