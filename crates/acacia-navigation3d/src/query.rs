//! Thread-safe pathfinding and spatial query engine. Operates on an
//! `Arc<NavMesh3D>`. Pathfinding runs A* over the polygon graph followed by
//! SSFA funnel smoothing; spatial queries accelerate point/AABB lookups
//! through the navmesh BVH.

use acacia_core::Vector3;
use acacia_core::engine::ToScript;
use std::collections::VecDeque;
use std::sync::Arc;

use glam::Vec3;
use hashbrown::HashSet;

use crate::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use crate::{NavPath3D, pathfind};
use acacia_navigation::area::{MAX_AREAS, NavAreaId};
use acacia_navigation::engine::stored_area;
use acacia_navigation::raycast::NavRaycastReason;

/// The point of a navmesh found by [`NavMeshQuery3D::sample_position`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct NavMeshHit3D {
    /// World-space position on the navmesh.
    pub position: Vector3,
    /// Surface normal at the hit point.
    pub normal: Vector3,
    /// Distance from the query origin.
    pub distance: f32,
    /// Index of the polygon containing the hit, within its tile on a tiled
    /// navmesh.
    pub polygon_index: u32,
    /// Area type of the hit polygon.
    pub area: NavAreaId,
}

impl Default for NavMeshHit3D {
    fn default() -> Self {
        Self {
            position: Vector3::ZERO,
            normal: Vector3::UNIT_Y,
            distance: 0.0,
            polygon_index: u32::MAX,
            area: NavAreaId::default(),
        }
    }
}

/// Where a navmesh raycast stopped before its end point, and why.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct NavRaycastHit3D {
    /// The farthest point the ray reached, or its start when it never got on
    /// the navmesh.
    pub point: Vector3,
    /// Out of the navmesh across the edge the ray stopped at, level with the
    /// ground, or zero when it stopped at none.
    pub normal: Vector3,
    /// Distance from the ray's start to [`Self::point`] over the XZ plane.
    pub distance: f32,
    /// Why the ray stopped.
    pub reason: NavRaycastReason,
}

impl NavRaycastHit3D {
    /// A ray from `start` that never got on a navmesh, for `reason`.
    pub(crate) fn at_start(start: Vector3, reason: NavRaycastReason) -> Self {
        Self {
            point: start,
            normal: Vector3::ZERO,
            distance: 0.0,
            reason,
        }
    }

    /// A ray from `start` that stopped at `point`, at an edge with `normal`.
    pub(crate) fn at_edge(start: Vec3, point: Vec3, normal: Vec3) -> Self {
        Self {
            point: point.to_script(),
            normal: normal.to_script(),
            distance: vec2_distance(start, point),
            reason: NavRaycastReason::Edge,
        }
    }
}

/// Thread-safe pathfinding and spatial query engine. Operates on a shared
/// [`NavMesh3D`]. Multiple queries can run on the same navmesh concurrently.
pub struct NavMeshQuery3D {
    nav_mesh: Arc<NavMesh3D>,
    /// Area cost table. Index = area id, value = cost multiplier.
    area_costs: [f32; MAX_AREAS],
}

impl NavMeshQuery3D {
    /// Construct a query engine over the given navmesh. Initializes the area
    /// cost table from the built-in defaults (Walkable=1.0, NotWalkable=0.0,
    /// Jump=2.0; everything else 1.0).
    pub fn new(nav_mesh: Arc<NavMesh3D>) -> Self {
        let mut area_costs = [1.0; MAX_AREAS];
        area_costs[acacia_navigation::area::AREA_WALKABLE as usize] = acacia_navigation::area::COST_WALKABLE;
        area_costs[acacia_navigation::area::AREA_NOT_WALKABLE as usize] = acacia_navigation::area::COST_NOT_WALKABLE;
        area_costs[acacia_navigation::area::AREA_JUMP as usize] = acacia_navigation::area::COST_JUMP;
        Self { nav_mesh, area_costs }
    }

    /// Set the traversal cost for an area. Cost of 0.0 makes the area
    /// impassable. Out-of-range indices are ignored.
    pub fn set_area_cost(&mut self, area: u8, cost: f32) {
        let idx = area as usize;
        if idx < MAX_AREAS {
            self.area_costs[idx] = cost;
        }
    }

    /// Return the current cost for the given area.
    pub fn area_cost(&self, area: u8) -> f32 {
        let idx = area as usize;
        if idx < MAX_AREAS { self.area_costs[idx] } else { 0.0 }
    }

    /// Access the underlying baked navmesh.
    pub fn nav_mesh(&self) -> &Arc<NavMesh3D> {
        &self.nav_mesh
    }

    /// Snapshot of the area cost table. Useful for handing off pathfinding to
    /// a background thread without locking the query.
    pub(crate) fn area_costs_snapshot(&self) -> [f32; MAX_AREAS] {
        self.area_costs
    }

    /// Find the shortest path from `start` to `goal`. Returns
    /// [`NavPath3D::empty`] when either endpoint is off the navmesh or the goal
    /// is unreachable.
    pub fn find_path(&self, start: Vec3, goal: Vec3) -> NavPath3D {
        let (start_poly, start_proj) = match self.find_nearest_poly(start, default_extents()) {
            Some(hit) => hit,
            None => return NavPath3D::empty(),
        };
        let (goal_poly, goal_proj) = match self.find_nearest_poly(goal, default_extents()) {
            Some(hit) => hit,
            None => return NavPath3D::empty(),
        };
        pathfind::find_path(
            &self.nav_mesh,
            &self.area_costs,
            start_poly,
            start_proj,
            goal_poly,
            goal_proj,
        )
    }

    /// Find the nearest point on the navmesh to `pos`. Returns `None` if no
    /// point is within `max_distance`.
    pub fn sample_position(&self, pos: Vec3, max_distance: f32) -> Option<NavMeshHit3D> {
        sample_mesh(&self.nav_mesh, pos, max_distance)
    }

    /// Trace a ray along the navmesh surface and stop at the first edge that
    /// leads nowhere. `None` means the whole segment is walkable. The XZ
    /// projection of the ray is used; Y values are sampled along the path.
    /// Area costs do not stop the ray.
    pub fn raycast(&self, start: Vec3, end: Vec3) -> Option<NavRaycastHit3D> {
        let Some((mut current_poly, mut current_pos)) = self.find_nearest_poly(start, default_extents()) else {
            return Some(NavRaycastHit3D::at_start(
                start.to_script(),
                NavRaycastReason::StartOffMesh,
            ));
        };

        let polygons = self.nav_mesh.polygons();
        let vertices = self.nav_mesh.vertices();

        // Each polygon is crossed once, which ends a loop over bad adjacency.
        let mut visited: HashSet<u32> = HashSet::new();
        while visited.insert(current_poly) {
            let exit = polygon_ray_exit(&polygons[current_poly as usize], vertices, current_pos, end)?;
            current_pos = exit.point;
            if exit.neighbor == NavMeshPolygon3D::SENTINEL || visited.contains(&exit.neighbor) {
                return Some(NavRaycastHit3D::at_edge(start, exit.point, exit.normal));
            }
            current_poly = exit.neighbor;
        }
        Some(NavRaycastHit3D::at_edge(start, current_pos, Vec3::ZERO))
    }

    /// The point nearest to `position`, within reach of a path's end points, on
    /// a polygon whose area is not blocked.
    pub(crate) fn nearest_walkable(&self, position: Vec3) -> Option<Vec3> {
        self.nearest_poly_where(position, default_extents(), |poly| {
            let area = self.nav_mesh.polygons()[poly as usize].area;
            self.area_cost(area) > 0.0
        })
        .map(|(_, point)| point)
    }

    /// Whether `goal` is reachable from `start`. Cheaper than full
    /// pathfinding: flood-fills the polygon graph from `start`'s polygon and
    /// checks whether `goal`'s polygon was visited.
    pub fn is_reachable(&self, start: Vec3, goal: Vec3) -> bool {
        let start_poly = match self.find_nearest_poly(start, default_extents()) {
            Some((poly, _)) => poly,
            None => return false,
        };
        let goal_poly = match self.find_nearest_poly(goal, default_extents()) {
            Some((poly, _)) => poly,
            None => return false,
        };
        if start_poly == goal_poly {
            return true;
        }
        let polygons = self.nav_mesh.polygons();
        let mut visited: HashSet<u32> = HashSet::new();
        let mut queue: VecDeque<u32> = VecDeque::new();
        visited.insert(start_poly);
        queue.push_back(start_poly);
        while let Some(idx) = queue.pop_front() {
            if idx == goal_poly {
                return true;
            }
            let polygon = match polygons.get(idx as usize) {
                Some(p) => p,
                None => continue,
            };
            for &neighbor in polygon.neighbors.iter() {
                if neighbor == NavMeshPolygon3D::SENTINEL {
                    continue;
                }
                if visited.contains(&neighbor) {
                    continue;
                }
                let area = polygons.get(neighbor as usize).map(|p| p.area).unwrap_or(0);
                if (area as usize) < MAX_AREAS && self.area_costs[area as usize] <= 0.0 {
                    continue;
                }
                visited.insert(neighbor);
                queue.push_back(neighbor);
            }
        }
        false
    }

    /// Find the nearest polygon to `pos`, projecting onto its surface. The
    /// `extents` parameter forms an AABB `pos +/- extents` used to limit the
    /// candidate set; pass [`default_extents`] for a generous radius.
    pub fn find_nearest_poly(&self, pos: Vec3, extents: Vec3) -> Option<(u32, Vec3)> {
        self.nearest_poly_where(pos, extents, |_| true)
    }

    /// [`Self::find_nearest_poly`] over the polygons `accept` takes.
    fn nearest_poly_where(&self, pos: Vec3, extents: Vec3, accept: impl Fn(u32) -> bool) -> Option<(u32, Vec3)> {
        let extents = extents.abs();
        let bvh = self.nav_mesh.bvh();
        let candidates = if !bvh.nodes.is_empty() {
            bvh.query_aabb(pos - extents, pos + extents)
        } else {
            (0..self.nav_mesh.polygons().len() as u32).collect()
        };
        let mut best: Option<(u32, Vec3, f32)> = None;
        for poly_index in candidates.into_iter().filter(|&poly| accept(poly)) {
            let projection = match project_point_to_polygon(&self.nav_mesh, poly_index, pos) {
                Some(p) => p,
                None => continue,
            };
            // Reject projections that fall outside the requested extents.
            let dxyz = (projection.position - pos).abs();
            if dxyz.x > extents.x + 1e-5 || dxyz.y > extents.y + 1e-5 || dxyz.z > extents.z + 1e-5 {
                continue;
            }
            let distance = pos.distance(projection.position);
            match best {
                Some((_, _, best_d)) if best_d <= distance => {}
                _ => best = Some((poly_index, projection.position, distance)),
            }
        }
        best.map(|(poly, position, _)| (poly, position))
    }
}

/// Default extents used when the public API does not require the caller to
/// supply them. Generous on Y to capture detail vertices above the polygon
/// plane.
pub(crate) fn default_extents() -> Vec3 {
    Vec3::new(2.0, 4.0, 2.0)
}

#[derive(Clone, Copy, Debug)]
struct Projection {
    position: Vec3,
    normal: Vec3,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct EdgeExit {
    pub(crate) point: Vec3,
    pub(crate) neighbor: u32,
    pub(crate) normal: Vec3,
}

/// The point of `nav_mesh` nearest to `pos`, or `None` when none is within
/// `max_distance`.
pub(crate) fn sample_mesh(nav_mesh: &NavMesh3D, pos: Vec3, max_distance: f32) -> Option<NavMeshHit3D> {
    let max_distance = max_distance.max(0.0);
    let bvh = nav_mesh.bvh();
    let candidates = if !bvh.nodes.is_empty() {
        bvh.query_point(pos, max_distance)
    } else {
        (0..nav_mesh.polygons().len() as u32).collect()
    };
    if candidates.is_empty() {
        return None;
    }
    let mut best: Option<NavMeshHit3D> = None;
    for poly_index in candidates {
        if let Some(projection) = project_point_to_polygon(nav_mesh, poly_index, pos) {
            let distance = pos.distance(projection.position);
            if distance > max_distance + 1e-5 {
                continue;
            }
            match &best {
                Some(existing) if existing.distance <= distance => {}
                _ => {
                    let area = nav_mesh
                        .polygons()
                        .get(poly_index as usize)
                        .map(|p| p.area)
                        .unwrap_or(0);
                    best = Some(NavMeshHit3D {
                        position: projection.position.to_script(),
                        normal: projection.normal.to_script(),
                        distance,
                        polygon_index: poly_index,
                        area: stored_area(area),
                    });
                }
            }
        }
    }
    best
}

/// Project `pos` onto the named polygon's plane (and clamp into its XZ
/// boundary). Returns `None` for degenerate polygons.
fn project_point_to_polygon(nav_mesh: &NavMesh3D, poly_index: u32, pos: Vec3) -> Option<Projection> {
    let polygons = nav_mesh.polygons();
    let vertices = nav_mesh.vertices();
    let idx = poly_index as usize;
    if idx >= polygons.len() {
        return None;
    }
    let poly = &polygons[idx];
    let verts = active_vertices(poly, vertices);
    if verts.len() < 3 {
        return None;
    }

    // Compute the polygon plane normal from the first three vertices.
    let normal = polygon_normal(&verts);

    // Clamp the XZ projection of `pos` into the polygon.
    let target_xz = (pos.x, pos.z);
    let (clamped_xz, _inside) = clamp_point_to_polygon_xz(&verts, target_xz);

    // Compute Y from the polygon's plane equation. n . (p - v0) = 0 -> py = ...
    let v0 = verts[0];
    let py = if normal.y.abs() > 1e-6 {
        v0.y - (normal.x * (clamped_xz.0 - v0.x) + normal.z * (clamped_xz.1 - v0.z)) / normal.y
    } else {
        // Vertical polygon: use mean Y of vertices as a fallback.
        let mut sum = 0.0;
        for v in &verts {
            sum += v.y;
        }
        sum / verts.len() as f32
    };
    Some(Projection {
        position: Vec3::new(clamped_xz.0, py, clamped_xz.1),
        normal,
    })
}

fn polygon_normal(verts: &[Vec3]) -> Vec3 {
    if verts.len() < 3 {
        return Vec3::Y;
    }
    let a = verts[1] - verts[0];
    let b = verts[2] - verts[0];
    let cross = a.cross(b);
    if cross.length_squared() < 1e-12 {
        Vec3::Y
    } else {
        cross.normalize()
    }
}

fn active_vertices(poly: &NavMeshPolygon3D, vertices: &[Vec3]) -> Vec<Vec3> {
    let take = poly.vertex_count.min(6) as usize;
    let mut out = Vec::with_capacity(take);
    for &vi in poly.vertex_indices.iter().take(take) {
        if vi == NavMeshPolygon3D::SENTINEL {
            continue;
        }
        if let Some(v) = vertices.get(vi as usize) {
            out.push(*v);
        }
    }
    out
}

/// Clamp `(px, pz)` into the XZ outline of the polygon. Returns the clamped
/// point and whether the original point was already inside.
fn clamp_point_to_polygon_xz(verts: &[Vec3], p: (f32, f32)) -> ((f32, f32), bool) {
    if point_in_polygon_xz(verts, p) {
        return (p, true);
    }
    let mut best = verts[0];
    let mut best_d2 = f32::INFINITY;
    for i in 0..verts.len() {
        let a = verts[i];
        let b = verts[(i + 1) % verts.len()];
        let candidate = closest_point_on_segment_xz(a, b, p);
        let d2 = (candidate.x - p.0).powi(2) + (candidate.z - p.1).powi(2);
        if d2 < best_d2 {
            best_d2 = d2;
            best = candidate;
        }
    }
    ((best.x, best.z), false)
}

fn point_in_polygon_xz(verts: &[Vec3], p: (f32, f32)) -> bool {
    // Standard ray-casting / winding test in the XZ plane.
    let (px, pz) = p;
    let mut inside = false;
    let n = verts.len();
    let mut j = n - 1;
    for i in 0..n {
        let xi = verts[i].x;
        let zi = verts[i].z;
        let xj = verts[j].x;
        let zj = verts[j].z;
        let intersects = ((zi > pz) != (zj > pz)) && (px < (xj - xi) * (pz - zi) / (zj - zi + 1e-30) + xi);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn closest_point_on_segment_xz(a: Vec3, b: Vec3, p: (f32, f32)) -> Vec3 {
    let ax = a.x;
    let az = a.z;
    let bx = b.x;
    let bz = b.z;
    let dx = bx - ax;
    let dz = bz - az;
    let len2 = dx * dx + dz * dz;
    if len2 < 1e-12 {
        return a;
    }
    let t = ((p.0 - ax) * dx + (p.1 - az) * dz) / len2;
    let t = t.clamp(0.0, 1.0);
    Vec3::new(ax + t * dx, a.y + t * (b.y - a.y), az + t * dz)
}

fn vec2_distance(a: Vec3, b: Vec3) -> f32 {
    let dx = b.x - a.x;
    let dz = b.z - a.z;
    (dx * dx + dz * dz).sqrt()
}

/// Where the ray `start -> end` leaves the convex polygon it starts in, over
/// the XZ plane: the point, the neighbor across that edge, and the outward
/// normal of the edge. `None` when `end` lies within the polygon.
pub(crate) fn polygon_ray_exit(poly: &NavMeshPolygon3D, vertices: &[Vec3], start: Vec3, end: Vec3) -> Option<EdgeExit> {
    let verts = active_vertices(poly, vertices);
    let corner = *verts.first()?;
    let edges = || (0..verts.len()).map(|i| (i, verts[i], verts[(i + 1) % verts.len()]));
    // Twice the signed area tells the winding, and with it the outward side.
    let winding = edges()
        .map(|(_, a, b)| (a - corner, b - corner))
        .map(|(a, b)| a.x * b.z - b.x * a.z)
        .sum::<f32>()
        .signum();
    let direction = end - start;
    // The ray leaves through the edge it crosses first among those it heads out
    // of, so an edge it starts on and enters by does not count.
    edges()
        .filter_map(|(i, a, b)| {
            let normal = Vec3::new(b.z - a.z, 0.0, a.x - b.x).normalize_or_zero() * winding;
            let speed = direction.dot(normal);
            (speed > 0.0).then(|| (i, normal, (a - start).dot(normal) / speed))
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .filter(|(_, _, t)| *t <= 1.0)
        .map(|(i, normal, t)| EdgeExit {
            point: start + direction * t.max(0.0),
            neighbor: poly.neighbors.get(i).copied().unwrap_or(NavMeshPolygon3D::SENTINEL),
            normal,
        })
}

#[cfg(test)]
#[path = "tests/query/mod.rs"]
mod tests;
