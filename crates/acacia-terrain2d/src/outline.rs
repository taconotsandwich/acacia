//! Flattening a Terrain2D's spline into the outline it draws.
//!
//! A segment between two `Linear` points is a straight side and flattens to its end
//! point only; any other segment flattens to `detail` samples at even parameters of the
//! segment the spline itself samples. Closed outlines are returned counterclockwise;
//! open ones keep the points' direction.

use acacia_core::Geometry2D;
use acacia_core::engine::{ToGlam, script_slice};
use acacia_spline::engine::spline2d_segment;
use acacia_spline::{Spline2D, SplinePoint2D, SplineTangentMode};
use glam::Vec2;

/// The fewest samples a curved segment flattens to.
pub(crate) const MIN_DETAIL: u32 = 1;
/// The most samples a curved segment flattens to.
pub(crate) const MAX_DETAIL: u32 = 64;

/// How many segments a terrain draws: a closed shape needs three points and an open one
/// two, so a closed pair of points, which a spline traces as two segments, draws nothing.
pub(crate) fn drawn_segment_count(spline: &Spline2D) -> usize {
    let minimum = if spline.closed() { 3 } else { 2 };
    if spline.points().len() < minimum {
        0
    } else {
        spline.segment_count()
    }
}

/// Flattens the shape into `results` (cleared first). Closed outlines are made
/// counterclockwise by signed area and start at the first point; the closing segment is
/// implicit, so the first point is not repeated. Too few points give an empty outline.
pub(crate) fn compute(spline: &Spline2D, detail: u32, results: &mut Vec<Vec2>) {
    results.clear();
    match counterclockwise(spline, detail) {
        Some(reversed) => flatten(&reversed, detail, results),
        None => flatten(spline, detail, results),
    }
}

/// The spline reversed when it is closed and its flattened outline winds clockwise:
/// the first point stays first, the rest run backwards and each point's tangents swap
/// sides, which traces the same curve the other way round. `None` keeps the spline as
/// it is.
pub(crate) fn counterclockwise(spline: &Spline2D, detail: u32) -> Option<Spline2D> {
    if !spline.closed() || drawn_segment_count(spline) == 0 {
        return None;
    }
    let mut outline = Vec::new();
    flatten(spline, detail, &mut outline);
    if !Geometry2D::is_polygon_clockwise(script_slice(&outline)) {
        return None;
    }
    let points = spline.points();
    let reversed = reversed_order(points.len())
        .map(|index| SplinePoint2D {
            in_tangent: points[index].out_tangent,
            out_tangent: points[index].in_tangent,
            ..points[index]
        })
        .collect();
    Spline2D::default()
        .with_points(reversed)
        .ok()
        .map(|reversed| reversed.with_closed(true))
}

/// The authored index of each point of a reversed closed chain of `count` points: the
/// first point, then the rest backwards.
pub(crate) fn reversed_order(count: usize) -> impl Iterator<Item = usize> {
    (0..count.min(1)).chain((1..count).rev())
}

/// Appends the flattened chain in the points' own order: the first point, then each
/// segment's samples up to its end point. A closed chain stops before repeating the
/// first point.
pub(crate) fn flatten(spline: &Spline2D, detail: u32, out: &mut Vec<Vec2>) {
    let segments = drawn_segment_count(spline);
    if segments == 0 {
        return;
    }
    let detail = clamp_detail(detail);
    let points = spline.points();
    out.push(points[0].position.to_glam());
    for segment in 0..segments {
        let closing = spline.closed() && segment + 1 == segments;
        if is_straight(spline, segment) {
            if !closing {
                out.push(points[segment + 1].position.to_glam());
            }
            continue;
        }
        let Some(curve) = spline2d_segment(spline, segment) else {
            continue;
        };
        let samples = if closing { detail - 1 } else { detail };
        out.extend((1..=samples).map(|step| curve.value(step as f32 / detail as f32).to_glam()));
    }
}

/// The detail a caller asked for, within [`MIN_DETAIL`]..=[`MAX_DETAIL`].
pub(crate) fn clamp_detail(detail: u32) -> u32 {
    detail.clamp(MIN_DETAIL, MAX_DETAIL)
}

/// Whether segment `segment` is a straight side: both its ends are `Linear`.
pub(crate) fn is_straight(spline: &Spline2D, segment: usize) -> bool {
    let points = spline.points();
    let end = (segment + 1) % points.len();
    points[segment].mode == SplineTangentMode::Linear && points[end].mode == SplineTangentMode::Linear
}

#[cfg(test)]
#[path = "tests/terrain2d_outline/mod.rs"]
mod tests;
