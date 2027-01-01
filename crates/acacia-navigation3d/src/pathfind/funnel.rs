//! Smoothing an A* polygon corridor into a straight-line waypoint sequence.
//!
//! The shared edges between consecutive corridor polygons become portals.
//! The base funnel ([`acacia_navigation::funnel`]) walks them on the XZ plane
//! (Y is "up" for ground navmeshes), and each corner takes the Y of the
//! portal vertex it came from so the path follows the mesh surface height.

use acacia_core::engine::ToScript;
use acacia_navigation::corridor::Corridor;
use acacia_navigation::engine::{nav_path, nav_path_from_waypoints};
use acacia_navigation::funnel::{self, signed_area_2d};
use glam::{Vec2, Vec3};

use crate::NavPath3D;
use crate::nav_mesh::{NavMesh3D, NavMeshPolygon3D};

/// Smooth an A* polygon corridor into a waypoint path using SSFA. Returns
/// [`NavPath3D::empty`] when the corridor is empty.
pub(crate) fn smooth_corridor(nav_mesh: &NavMesh3D, corridor: &Corridor, start: Vec3, goal: Vec3) -> NavPath3D {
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
        return nav_path_from_waypoints(pts.to_script(), goal.to_script());
    }

    // Build the portal list. For each consecutive pair (A, B) in the
    // corridor, the portal is the pair of vertices on the shared edge,
    // oriented so the "left" vertex is to the left of the direction of
    // travel from the previous apex toward the portal midpoint. We refine
    // orientation iteratively during the funnel walk; initial orientation
    // chooses any valid pair.
    let portals = match build_portals(nav_mesh, corridor, start) {
        Some(p) => p,
        None => {
            // Adjacency missing between two polygons: fall back to a straight
            // line so we still return a non-empty path; but report it as not
            // complete.
            return nav_path(vec![start.to_script(), goal.to_script()], false, start.distance(goal));
        }
    };

    funnel_walk(&portals, start, goal)
}

#[derive(Clone, Copy, Debug)]
struct Portal {
    left: Vec3,
    right: Vec3,
}

/// Construct the portal sequence between consecutive corridor polygons.
/// Returns `None` if any consecutive polygon pair in the corridor does not
/// share a portal edge (corrupt adjacency).
fn build_portals(nav_mesh: &NavMesh3D, corridor: &Corridor, start: Vec3) -> Option<Vec<Portal>> {
    let mut portals: Vec<Portal> = Vec::with_capacity(corridor.polygons.len());
    let vertices = nav_mesh.vertices();
    let polygons = nav_mesh.polygons();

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
        let cross = signed_area_2d(vec2_xz(last_apex), vec2_xz(last_apex) + vec2_xz(dir), vec2_xz(p0));
        let (left, right) = if cross > 0.0 { (p1, p0) } else { (p0, p1) };
        portals.push(Portal { left, right });

        // Advance the apex hint to the portal midpoint so the next portal's
        // orientation reflects the current travel direction. We use the
        // midpoint rather than tracking the real apex, since orientation only
        // affects path quality, not correctness.
        last_apex = mid;
    }

    Some(portals)
}

fn shared_edge(a: &NavMeshPolygon3D, b: &NavMeshPolygon3D) -> Option<(u32, u32)> {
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

fn active_vertices(poly: &NavMeshPolygon3D) -> Vec<u32> {
    let take = poly.vertex_count.min(6) as usize;
    poly.vertex_indices
        .iter()
        .take(take)
        .copied()
        .filter(|&v| v != NavMeshPolygon3D::SENTINEL)
        .collect()
}

/// Walk the base funnel over the XZ projection of `portals`, then lift each
/// corner to the portal vertex it came from.
fn funnel_walk(portals: &[Portal], start: Vec3, goal: Vec3) -> NavPath3D {
    let planar: Vec<[Vec2; 2]> = portals
        .iter()
        .map(|portal| [vec2_xz(portal.left), vec2_xz(portal.right)])
        .collect();
    let mut corners = Vec::with_capacity(portals.len() + 2);
    funnel::funnel_walk(vec2_xz(start), vec2_xz(goal), &planar, &mut corners);

    let mut path: Vec<Vec3> = corners
        .iter()
        .enumerate()
        .map(|(i, corner)| match corner.portal {
            Some(index) => {
                let portal = portals[index];
                if corner.position == vec2_xz(portal.left) {
                    portal.left
                } else {
                    portal.right
                }
            }
            None if i == 0 => start,
            None => goal,
        })
        .collect();

    // The planar walk drops a goal straight above or below the last corner;
    // the path still has to reach it.
    if path.last().is_none_or(|last| last.distance_squared(goal) > 1e-10) {
        path.push(goal);
    }

    // Dedupe trivially-close adjacent waypoints (under 1e-5 world units) to
    // keep downstream code simple. Always preserve start and goal.
    let cleaned = dedupe_close(path);

    nav_path_from_waypoints(cleaned.to_script(), goal.to_script())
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

#[cfg(test)]
#[path = "../tests/pathfind/funnel/mod.rs"]
mod tests;
