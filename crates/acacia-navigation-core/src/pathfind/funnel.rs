//! Simple Stupid Funnel Algorithm (Mikko Mononen) for smoothing an A* polygon
//! corridor into a straight-line waypoint sequence.
//!
//! The funnel is a 2D cone bounded by the apex (current waypoint root) and the
//! left/right endpoints of the next portal. For each portal between
//! consecutive corridor polygons:
//!
//! 1. Tighten the right boundary if the new right portal endpoint narrows the
//!    funnel without crossing the left boundary.
//! 2. Tighten the left boundary similarly.
//! 3. If either boundary crosses the other, the path must turn: emit the
//!    crossed boundary's endpoint as a waypoint and restart the funnel from
//!    there.
//!
//! The algorithm operates on the XZ plane (Y is "up" for ground navmeshes);
//! waypoint Y values are interpolated from portal vertices so the resulting
//! path follows the mesh surface height.

use glam::{Vec2, Vec3};

use super::Corridor;
use crate::navmesh::{NavMesh3D, NavMeshPolygon};
use crate::path::NavPath3D;

/// Smooth an A* polygon corridor into a waypoint path using SSFA. Returns
/// [`NavPath3D::empty`] when the corridor is empty.
pub(crate) fn smooth_corridor(
    navmesh: &NavMesh3D,
    corridor: &Corridor,
    start: Vec3,
    goal: Vec3,
) -> NavPath3D {
    if corridor.polygons.is_empty() {
        return NavPath3D::empty();
    }

    // Single-polygon corridor: straight line from start to goal.
    if corridor.polygons.len() == 1 {
        let mut pts = Vec::with_capacity(2);
        pts.push(start);
        if start.distance_squared(goal) > f32::EPSILON {
            pts.push(goal);
        }
        return NavPath3D::from_waypoints(pts, goal);
    }

    // Build the portal list. For each consecutive pair (A, B) in the
    // corridor, the portal is the pair of vertices on the shared edge,
    // oriented so the "left" vertex is to the left of the direction of
    // travel from the previous apex toward the portal midpoint. We refine
    // orientation iteratively during the funnel walk; initial orientation
    // chooses any valid pair.
    let portals = match build_portals(navmesh, corridor, start, goal) {
        Some(p) => p,
        None => {
            // Adjacency missing between two polygons: fall back to a straight
            // line so we still return a non-empty path; but report it as not
            // complete.
            return NavPath3D::new(vec![start, goal], false, start.distance(goal));
        }
    };

    funnel_walk(&portals, start, goal)
}

#[derive(Clone, Copy, Debug)]
struct Portal {
    left: Vec3,
    right: Vec3,
}

/// Construct the portal sequence terminated by a degenerate "goal portal"
/// whose left == right == goal. Returns `None` if any consecutive polygon
/// pair in the corridor does not share a portal edge (corrupt adjacency).
fn build_portals(
    navmesh: &NavMesh3D,
    corridor: &Corridor,
    start: Vec3,
    goal: Vec3,
) -> Option<Vec<Portal>> {
    let mut portals: Vec<Portal> = Vec::with_capacity(corridor.polygons.len());
    let vertices = navmesh.vertices();
    let polygons = navmesh.polygons();

    let mut last_apex = start;

    for window in corridor.polygons.windows(2) {
        let a_idx = window[0] as usize;
        let b_idx = window[1] as usize;
        if a_idx >= polygons.len() || b_idx >= polygons.len() {
            return None;
        }
        let a = &polygons[a_idx];
        let b = &polygons[b_idx];

        // Find the shared edge: two vertex indices appearing in both polygons
        // as consecutive entries in the vertex_indices ring.
        let (v0, v1) = shared_edge(a, b)?;
        let p0 = vertices.get(v0 as usize).copied().unwrap_or(Vec3::ZERO);
        let p1 = vertices.get(v1 as usize).copied().unwrap_or(Vec3::ZERO);

        // Orient portal so `left` lies to the left of the travel direction
        // (from the last apex toward the portal midpoint), and `right` to the
        // right. The `signed_area_2d(a, b, c)` returns positive when c is on
        // the clockwise side of a->b (the "right" in screen-XZ with Y up), so
        // we assign p0 to `right` when cross > 0 and to `left` otherwise.
        let mid = (p0 + p1) * 0.5;
        let dir = mid - last_apex;
        let cross = signed_area_2d(
            vec2_xz(last_apex),
            vec2_xz(last_apex) + vec2_xz(dir),
            vec2_xz(p0),
        );
        let (left, right) = if cross > 0.0 { (p1, p0) } else { (p0, p1) };
        portals.push(Portal { left, right });

        // Advance the apex hint to the portal midpoint so the next portal's
        // orientation reflects the current travel direction. We use the
        // midpoint rather than tracking the real apex, since orientation only
        // affects path quality, not correctness.
        last_apex = mid;
    }

    // Final "goal portal" - both endpoints at the goal.
    portals.push(Portal {
        left: goal,
        right: goal,
    });

    Some(portals)
}

fn shared_edge(a: &NavMeshPolygon, b: &NavMeshPolygon) -> Option<(u32, u32)> {
    let av = active_vertices(a);
    let bv = active_vertices(b);
    let na = av.len();
    let nb = bv.len();
    if na < 2 || nb < 2 {
        return None;
    }
    // For each edge of A, look for the matching reversed edge of B (since
    // the ring orientations are consistent across the mesh).
    for i in 0..na {
        let v0 = av[i];
        let v1 = av[(i + 1) % na];
        for j in 0..nb {
            let u0 = bv[j];
            let u1 = bv[(j + 1) % nb];
            if v0 == u1 && v1 == u0 {
                return Some((v0, v1));
            }
            // Also accept same orientation in case the mesh was constructed
            // with non-canonical winding.
            if v0 == u0 && v1 == u1 {
                return Some((v0, v1));
            }
        }
    }
    None
}

fn active_vertices(poly: &NavMeshPolygon) -> Vec<u32> {
    let take = poly.vertex_count.min(6) as usize;
    poly.vertex_indices
        .iter()
        .take(take)
        .copied()
        .filter(|&v| v != NavMeshPolygon::SENTINEL)
        .collect()
}

/// Standard SSFA loop. `portals` ends with a degenerate (left == right) goal
/// portal so the loop naturally emits the goal as the final waypoint.
fn funnel_walk(portals: &[Portal], start: Vec3, goal: Vec3) -> NavPath3D {
    let mut path: Vec<Vec3> = Vec::with_capacity(portals.len() + 2);
    path.push(start);

    if portals.is_empty() {
        path.push(goal);
        return NavPath3D::from_waypoints(path, goal);
    }

    let mut apex = start;
    let mut left = portals[0].left;
    let mut right = portals[0].right;
    #[allow(unused_assignments)]
    let mut apex_index = 0_usize;
    let mut left_index = 0_usize;
    let mut right_index = 0_usize;

    let mut i = 1_usize;
    while i < portals.len() {
        let new_left = portals[i].left;
        let new_right = portals[i].right;

        // Update the right vertex.
        if triangle_area_2d(apex, right, new_right) <= 0.0 {
            if apex == right || triangle_area_2d(apex, left, new_right) > 0.0 {
                // Tighten the funnel.
                right = new_right;
                right_index = i;
            } else {
                // Right crosses over left: emit the left endpoint as a
                // waypoint and restart from there.
                path.push(left);
                apex = left;
                apex_index = left_index;
                // Reset the funnel.
                left = apex;
                right = apex;
                left_index = apex_index;
                right_index = apex_index;
                i = apex_index + 1;
                continue;
            }
        }

        // Update the left vertex.
        if triangle_area_2d(apex, left, new_left) >= 0.0 {
            if apex == left || triangle_area_2d(apex, right, new_left) < 0.0 {
                left = new_left;
                left_index = i;
            } else {
                path.push(right);
                apex = right;
                apex_index = right_index;
                left = apex;
                right = apex;
                left_index = apex_index;
                right_index = apex_index;
                i = apex_index + 1;
                continue;
            }
        }

        i += 1;
    }

    // Append the goal if it's not already there (it might be if the funnel
    // collapsed onto it in the final iteration).
    if path
        .last()
        .map(|p| p.distance_squared(goal) > 1e-10)
        .unwrap_or(true)
    {
        path.push(goal);
    }

    // Dedupe trivially-close adjacent waypoints (under 1e-5 world units) to
    // keep downstream code simple. Always preserve start and goal.
    let cleaned = dedupe_close(path);

    NavPath3D::from_waypoints(cleaned, goal)
}

fn dedupe_close(mut pts: Vec<Vec3>) -> Vec<Vec3> {
    if pts.len() < 3 {
        return pts;
    }
    let mut out: Vec<Vec3> = Vec::with_capacity(pts.len());
    out.push(pts.remove(0));
    while pts.len() > 1 {
        let candidate = pts.remove(0);
        if candidate.distance_squared(*out.last().unwrap()) > 1e-10 {
            out.push(candidate);
        }
    }
    out.push(pts.remove(0));
    out
}

fn vec2_xz(v: Vec3) -> Vec2 {
    Vec2::new(v.x, v.z)
}

/// Signed triangle area in the XZ plane. Positive = counter-clockwise.
fn triangle_area_2d(a: Vec3, b: Vec3, c: Vec3) -> f32 {
    let a = vec2_xz(a);
    let b = vec2_xz(b);
    let c = vec2_xz(c);
    let ax = b.x - a.x;
    let ay = b.y - a.y;
    let bx = c.x - a.x;
    let by = c.y - a.y;
    bx * ay - ax * by
}

fn signed_area_2d(a: Vec2, b: Vec2, c: Vec2) -> f32 {
    let ax = b.x - a.x;
    let ay = b.y - a.y;
    let bx = c.x - a.x;
    let by = c.y - a.y;
    bx * ay - ax * by
}

#[cfg(test)]
#[path = "../tests/pathfind/funnel/mod.rs"]
mod tests;
