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
mod tests {
    use super::*;
    use crate::pathfind::Corridor;

    fn make_triangle(verts: [u32; 3], neighbors: [u32; 3]) -> NavMeshPolygon {
        let mut vertex_indices = [NavMeshPolygon::SENTINEL; 6];
        vertex_indices[0] = verts[0];
        vertex_indices[1] = verts[1];
        vertex_indices[2] = verts[2];
        let mut ns = [NavMeshPolygon::SENTINEL; 6];
        ns[0] = neighbors[0];
        ns[1] = neighbors[1];
        ns[2] = neighbors[2];
        NavMeshPolygon {
            vertex_indices,
            neighbors: ns,
            vertex_count: 3,
            area: 0,
        }
    }

    /// Three triangles forming a straight corridor on the XZ plane:
    ///
    ///   v0 ---- v1 ---- v3 ---- v5
    ///   |   t0  |   t1  |   t2  |
    ///   v2 ---- v4 ---- v6 ---- v7
    ///
    /// Wait - triangles only have 3 vertices. We'll use a sequence of three
    /// triangles whose shared edges link them in a strip.
    fn straight_corridor_mesh() -> NavMesh3D {
        // Strip of 3 triangles along +X. Each triangle shares an edge with
        // the next.
        //
        //   v0(0,0,0) -- v1(1,0,0) -- v3(2,0,0) -- v5(3,0,0)
        //         t0    /    t1     /    t2
        //   v2(0,0,1) -- v4(1,0,1) -- v6(2,0,1) -- v7(3,0,1)
        //
        // Triangulate as right triangles. Triangle ordering chosen so
        // adjacency edges are easy to identify:
        //   t0: (v0, v1, v2) - shares (v1, v2) with t1
        //   t1: (v1, v4, v2) -- wait, that's the same as t0 in another orientation
        //
        // Simpler: use a fan of triangles all sharing v2.
        // t0: (v0, v1, v2) shares (v1, v2) with t1.
        // t1: (v1, v3, v2) -- but v3 has different z.
        //
        // Cleanest: use a strip:
        //   t0: vertices a,b,c, where (b,c) is shared with t1
        //   t1: vertices c,b,d, where (d,c) is shared with t2
        //   etc.
        let vertices = vec![
            Vec3::new(0.0, 0.0, 0.0), // 0
            Vec3::new(1.0, 0.0, 0.0), // 1
            Vec3::new(0.0, 0.0, 1.0), // 2
            Vec3::new(1.0, 0.0, 1.0), // 3
            Vec3::new(2.0, 0.0, 0.0), // 4
            Vec3::new(2.0, 0.0, 1.0), // 5
        ];
        // t0 vertices (0,1,2). Shared edge with t1 is (1,2).
        // t1 vertices (1,3,2). Wait - (1,3) shared with t2.
        // Actually let's use:
        //   t0: (0, 1, 2). Edge (1,2) shared with t1.
        //   t1: (1, 3, 2). But we need t1 to share (3, ...) with t2.
        //   Edge (3,1) of t1: shared with what?
        //
        // We need a 3-polygon corridor where each adjacent pair shares an
        // edge. Let's just build a fan: t0-(0,1,2), t1-(1,3,2), t2-(3,5,2)?
        // Edge (2,3) of t1 should match edge (3,2) of t2.
        // t2: (3, 5, 2). Edges of t2 are (3,5), (5,2), (2,3). Yes -- (2,3) reversed.
        let polys = vec![
            make_triangle(
                [0, 1, 2],
                [NavMeshPolygon::SENTINEL, 1, NavMeshPolygon::SENTINEL],
            ),
            make_triangle([1, 3, 2], [NavMeshPolygon::SENTINEL, 2, 0]),
            make_triangle(
                [3, 5, 2],
                [NavMeshPolygon::SENTINEL, NavMeshPolygon::SENTINEL, 1],
            ),
        ];
        let area_ids = vec![0u8; 3];
        let bvh = crate::bvh::NavBvh::build(&polys, &vertices);
        let mut mesh = NavMesh3D::new(0);
        mesh.set_for_test(vertices, polys, area_ids, bvh);
        mesh
    }

    #[test]
    fn funnel_empty_corridor_returns_empty_path() {
        let mesh = NavMesh3D::new(0);
        let path = smooth_corridor(
            &mesh,
            &Corridor::default(),
            Vec3::ZERO,
            Vec3::new(1.0, 0.0, 1.0),
        );
        assert!(path.is_empty());
    }

    #[test]
    fn funnel_single_polygon_emits_start_and_goal() {
        let mesh = straight_corridor_mesh();
        let corridor = Corridor {
            polygons: vec![0],
            cost: 0.0,
        };
        let path = smooth_corridor(
            &mesh,
            &corridor,
            Vec3::new(0.1, 0.0, 0.5),
            Vec3::new(0.4, 0.0, 0.6),
        );
        let wps = path.waypoints();
        assert_eq!(wps.len(), 2);
        assert!(wps[0].distance(Vec3::new(0.1, 0.0, 0.5)) < 1e-5);
        assert!(wps[1].distance(Vec3::new(0.4, 0.0, 0.6)) < 1e-5);
    }

    #[test]
    fn funnel_on_corridor_within_bounds() {
        // 3-polygon corridor from start near v0 to goal near v5.
        let mesh = straight_corridor_mesh();
        let corridor = Corridor {
            polygons: vec![0, 1, 2],
            cost: 0.0,
        };
        let start = Vec3::new(0.1, 0.0, 0.5);
        let goal = Vec3::new(1.9, 0.0, 0.5);
        let path = smooth_corridor(&mesh, &corridor, start, goal);
        let wps = path.waypoints();
        assert!(!wps.is_empty());
        let bounds_min = Vec3::new(0.0, 0.0, 0.0);
        let bounds_max = Vec3::new(2.0, 0.0, 1.0);
        for wp in wps {
            assert!(
                wp.x >= bounds_min.x - 1e-4 && wp.x <= bounds_max.x + 1e-4,
                "waypoint x out of bounds: {wp:?}"
            );
            assert!(
                wp.z >= bounds_min.z - 1e-4 && wp.z <= bounds_max.z + 1e-4,
                "waypoint z out of bounds: {wp:?}"
            );
        }
        assert!(wps.first().unwrap().distance(start) < 1e-4);
        assert!(wps.last().unwrap().distance(goal) < 1e-4);
    }

    /// L-shaped corridor built from three quads: A at (0,0)-(2,2), B at
    /// (0,2)-(2,4), C at (2,2)-(4,4). A path from inside A to inside C must
    /// detour around the inner corner at (2,0,2); the straight start->goal
    /// line leaves the navmesh. SSFA must emit an intermediate waypoint near
    /// that corner.
    #[test]
    fn funnel_emits_apex_on_crossing() {
        let vertices = vec![
            Vec3::new(0.0, 0.0, 0.0), // 0
            Vec3::new(2.0, 0.0, 0.0), // 1
            Vec3::new(2.0, 0.0, 2.0), // 2
            Vec3::new(0.0, 0.0, 2.0), // 3
            Vec3::new(0.0, 0.0, 4.0), // 4
            Vec3::new(2.0, 0.0, 4.0), // 5
            Vec3::new(4.0, 0.0, 2.0), // 6
            Vec3::new(4.0, 0.0, 4.0), // 7
        ];
        // Quad A (CCW from bottom-left): 0,1,2,3. Edges: (0,1),(1,2),(2,3),(3,0).
        // Quad B (CCW from bottom-left): 3,2,5,4. Edges: (3,2),(2,5),(5,4),(4,3).
        //   Shared edge with A: (3,2) reversed of A's (2,3).
        //   Shared edge with C: (2,5).
        // Quad C (CCW from bottom-left): 2,6,7,5. Edges: (2,6),(6,7),(7,5),(5,2).
        //   Shared edge with B: (5,2) reversed of B's (2,5).
        let polys = vec![
            make_quad(
                [0, 1, 2, 3],
                [
                    NavMeshPolygon::SENTINEL,
                    NavMeshPolygon::SENTINEL,
                    1,
                    NavMeshPolygon::SENTINEL,
                ],
            ),
            make_quad(
                [3, 2, 5, 4],
                [0, 2, NavMeshPolygon::SENTINEL, NavMeshPolygon::SENTINEL],
            ),
            make_quad(
                [2, 6, 7, 5],
                [
                    NavMeshPolygon::SENTINEL,
                    NavMeshPolygon::SENTINEL,
                    NavMeshPolygon::SENTINEL,
                    1,
                ],
            ),
        ];
        let area_ids = vec![0u8; 3];
        let bvh = crate::bvh::NavBvh::build(&polys, &vertices);
        let mut mesh = NavMesh3D::new(0);
        mesh.set_for_test(vertices, polys, area_ids, bvh);

        let corridor = Corridor {
            polygons: vec![0, 1, 2],
            cost: 0.0,
        };
        let start = Vec3::new(1.0, 0.0, 0.5);
        let goal = Vec3::new(3.5, 0.0, 3.5);
        let path = smooth_corridor(&mesh, &corridor, start, goal);
        let wps = path.waypoints();
        // Path must include start, at least one intermediate apex, and goal.
        assert!(wps.len() >= 3, "expected bend waypoint, got {wps:?}");
        // First and last endpoints check out.
        assert!(wps.first().unwrap().distance(start) < 1e-4);
        assert!(wps.last().unwrap().distance(goal) < 1e-4);
        // Intermediate waypoint should sit near the inner corner at (2, 0, 2).
        let middle = wps[1];
        assert!(
            middle.distance(Vec3::new(2.0, 0.0, 2.0)) < 0.5,
            "expected mid-waypoint near corner, got {middle:?}"
        );
    }

    fn make_quad(verts: [u32; 4], neighbors: [u32; 4]) -> NavMeshPolygon {
        let mut vertex_indices = [NavMeshPolygon::SENTINEL; 6];
        vertex_indices[0] = verts[0];
        vertex_indices[1] = verts[1];
        vertex_indices[2] = verts[2];
        vertex_indices[3] = verts[3];
        let mut ns = [NavMeshPolygon::SENTINEL; 6];
        ns[0] = neighbors[0];
        ns[1] = neighbors[1];
        ns[2] = neighbors[2];
        ns[3] = neighbors[3];
        NavMeshPolygon {
            vertex_indices,
            neighbors: ns,
            vertex_count: 4,
            area: 0,
        }
    }
}
