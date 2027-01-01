//! Closest points on segments and 2D polygon operations.

use alloc::vec::Vec;

use crate::{Vector2, Vector3};

/// 2D geometry: closest points on segments and polygon operations.
///
/// A polygon is its vertices in order, closed from the last back to the
/// first. Counterclockwise is the positive winding.
pub struct Geometry2D;

impl Geometry2D {
    /// The point of the segment from `start` to `end` closest to `point`.
    pub fn closest_point_on_segment(start: Vector2, end: Vector2, point: Vector2) -> Vector2 {
        let edge = end - start;
        let length_squared = edge.length_squared();
        if length_squared <= 0.0 {
            return start;
        }
        start + edge * ((point - start).dot(edge) / length_squared).clamp(0.0, 1.0)
    }

    /// The shoelace area of `polygon`: positive when it winds counterclockwise.
    pub fn polygon_signed_area(polygon: &[Vector2]) -> f32 {
        let Some(&last) = polygon.last() else {
            return 0.0;
        };
        let mut previous = last;
        let mut twice = 0.0;
        for &point in polygon {
            twice += previous.cross(point);
            previous = point;
        }
        twice * 0.5
    }

    /// Whether `polygon` winds clockwise: its signed area is negative.
    pub fn is_polygon_clockwise(polygon: &[Vector2]) -> bool {
        Self::polygon_signed_area(polygon) < 0.0
    }

    /// Whether `point` lies inside `polygon` by the even-odd rule, which also
    /// holds for self-intersecting outlines. Points on an edge may fall either way.
    pub fn polygon_contains_point(polygon: &[Vector2], point: Vector2) -> bool {
        let Some(&last) = polygon.last() else {
            return false;
        };
        let mut previous = last;
        let mut inside = false;
        for &current in polygon {
            if (current.y > point.y) != (previous.y > point.y) {
                let slope = (previous.x - current.x) / (previous.y - current.y);
                let crossing = current.x + (point.y - current.y) * slope;
                if point.x < crossing {
                    inside = !inside;
                }
            }
            previous = current;
        }
        inside
    }

    /// The convex hull of `points`, counterclockwise from the lowest-x (then
    /// lowest-y) point, without collinear points. Fewer than three distinct
    /// points come back as they are, deduplicated and sorted.
    pub fn convex_hull(points: &[Vector2]) -> Vec<Vector2> {
        let mut sorted: Vec<Vector2> = points.to_vec();
        sorted.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
        sorted.dedup();
        if sorted.len() < 3 {
            return sorted;
        }
        // Andrew's monotone chain: the lower chain left to right, then the
        // upper chain right to left, never popping into the lower one.
        let turns_left = |hull: &[Vector2], point: Vector2| {
            let [a, b] = [hull[hull.len() - 2], hull[hull.len() - 1]];
            (b - a).cross(point - a) > 0.0
        };
        let mut hull: Vec<Vector2> = Vec::with_capacity(sorted.len() + 1);
        for &point in &sorted {
            while hull.len() >= 2 && !turns_left(&hull, point) {
                hull.pop();
            }
            hull.push(point);
        }
        let lower_len = hull.len() + 1;
        for &point in sorted.iter().rev().skip(1) {
            while hull.len() >= lower_len && !turns_left(&hull, point) {
                hull.pop();
            }
            hull.push(point);
        }
        hull.pop();
        hull
    }
}

/// 3D geometry: closest points on segments.
pub struct Geometry3D;

impl Geometry3D {
    /// The point of the segment from `start` to `end` closest to `point`.
    pub fn closest_point_on_segment(start: Vector3, end: Vector3, point: Vector3) -> Vector3 {
        let edge = end - start;
        let length_squared = edge.length_squared();
        if length_squared <= 0.0 {
            return start;
        }
        start + edge * ((point - start).dot(edge) / length_squared).clamp(0.0, 1.0)
    }

    /// The closest pair of points between the segment from `first_start` to
    /// `first_end` and the one from `second_start` to `second_end`: the point
    /// on the first segment, then the one on the second. For parallel segments
    /// the pair is one of the closest.
    pub fn closest_points_between_segments(
        first_start: Vector3,
        first_end: Vector3,
        second_start: Vector3,
        second_end: Vector3,
    ) -> (Vector3, Vector3) {
        let first = first_end - first_start;
        let second = second_end - second_start;
        let offset = first_start - second_start;
        let first_squared = first.length_squared();
        let second_squared = second.length_squared();
        let second_offset = second.dot(offset);
        if first_squared <= 0.0 && second_squared <= 0.0 {
            return (first_start, second_start);
        }
        let (s, t) = if first_squared <= 0.0 {
            (0.0, (second_offset / second_squared).clamp(0.0, 1.0))
        } else {
            let first_offset = first.dot(offset);
            if second_squared <= 0.0 {
                ((-first_offset / first_squared).clamp(0.0, 1.0), 0.0)
            } else {
                let cross = first.dot(second);
                let denominator = first_squared * second_squared - cross * cross;
                let mut s = if denominator > 0.0 {
                    ((cross * second_offset - first_offset * second_squared) / denominator).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let mut t = (cross * s + second_offset) / second_squared;
                if t < 0.0 {
                    t = 0.0;
                    s = (-first_offset / first_squared).clamp(0.0, 1.0);
                } else if t > 1.0 {
                    t = 1.0;
                    s = ((cross - first_offset) / first_squared).clamp(0.0, 1.0);
                }
                (s, t)
            }
        };
        (first_start + first * s, second_start + second * t)
    }
}

#[cfg(test)]
#[path = "tests/geometry.rs"]
mod tests;
