//! Simple Stupid Funnel Algorithm (Mikko Mononen) over a planar portal
//! sequence, for any dimension that can project its corridor onto a plane.
//!
//! The funnel is a cone from the apex (the last corner) to the left and right
//! ends of the next portal. Each portal tightens the side it narrows; when a
//! side crosses the other, the crossed side's end becomes a corner and the
//! funnel restarts from it.

use glam::Vec2;

/// A corner of the smoothed path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FunnelCorner {
    /// Corner position on the plane.
    pub position: Vec2,
    /// Index of the portal whose end this corner is, or `None` for the start
    /// and the goal. A caller that projected its portals onto the plane reads
    /// the corner's height from that portal's end.
    pub portal: Option<usize>,
}

/// Walk the funnel from `start` through `portals` to `goal`, writing the path
/// corners into `out` (cleared first).
///
/// Each portal is `[left, right]` as seen travelling toward the goal. The
/// goal acts as a final portal of zero width. The path starts with `start`
/// and ends with `goal`.
pub fn funnel_walk(start: Vec2, goal: Vec2, portals: &[[Vec2; 2]], out: &mut Vec<FunnelCorner>) {
    out.clear();
    out.push(FunnelCorner {
        position: start,
        portal: None,
    });

    let portal = |index: usize| portals.get(index).copied().unwrap_or([goal, goal]);
    let corner = |position: Vec2, index: usize| FunnelCorner {
        position,
        portal: (index < portals.len()).then_some(index),
    };

    let mut apex = start;
    let [mut left, mut right] = portal(0);
    let mut left_index = 0_usize;
    let mut right_index = 0_usize;

    let mut i = 1_usize;
    while i <= portals.len() {
        let [new_left, new_right] = portal(i);

        if signed_area_2d(apex, right, new_right) <= 0.0 {
            if apex == right || signed_area_2d(apex, left, new_right) > 0.0 {
                right = new_right;
                right_index = i;
            } else {
                // The right side crosses the left: the left end is a corner.
                out.push(corner(left, left_index));
                apex = left;
                right = left;
                right_index = left_index;
                i = left_index + 1;
                continue;
            }
        }

        if signed_area_2d(apex, left, new_left) >= 0.0 {
            if apex == left || signed_area_2d(apex, right, new_left) < 0.0 {
                left = new_left;
                left_index = i;
            } else {
                // The left side crosses the right: the right end is a corner.
                out.push(corner(right, right_index));
                apex = right;
                left = right;
                left_index = right_index;
                i = right_index + 1;
                continue;
            }
        }

        i += 1;
    }

    // The funnel may already have collapsed onto the goal.
    if out
        .last()
        .is_none_or(|last| last.position.distance_squared(goal) > 1e-10)
    {
        out.push(FunnelCorner {
            position: goal,
            portal: None,
        });
    }
}

/// Twice the signed area of the triangle `a`, `b`, `c`: positive when `c`
/// lies clockwise of the ray from `a` through `b`, negative when it lies
/// counter-clockwise, zero when the three are collinear.
pub fn signed_area_2d(a: Vec2, b: Vec2, c: Vec2) -> f32 {
    let ax = b.x - a.x;
    let ay = b.y - a.y;
    let bx = c.x - a.x;
    let by = c.y - a.y;
    bx * ay - ax * by
}

#[cfg(test)]
#[path = "tests/funnel/mod.rs"]
mod tests;
