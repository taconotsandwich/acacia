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

/// Result of a spatial navmesh query (`SamplePosition`, `Raycast`).
#[derive(Clone, Debug, PartialEq)]
pub struct NavMeshHit3D {
    /// World-space position on the navmesh.
    pub position: Vector3,
    /// Surface normal at the hit point.
    pub normal: Vector3,
    /// Distance from the query origin.
    pub distance: f32,
    /// Index of the navmesh polygon containing the hit.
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

/// Result of a navmesh raycast: whether the ray stayed on the navmesh, the
/// farthest point reached, and the surface normal at that point.
#[derive(Clone, Debug, PartialEq)]
pub struct NavMeshRaycastResult3D {
    /// Whether the ray reached the end point without leaving the navmesh.
    pub hit: bool,
    /// The farthest point along the ray that is still on the navmesh.
    pub position: Vec3,
    /// Surface normal at the hit point (if the ray left the navmesh).
    pub normal: Vec3,
    /// Distance traveled along the ray.
    pub distance: f32,
}

impl Default for NavMeshRaycastResult3D {
    fn default() -> Self {
        Self {
            hit: false,
            position: Vec3::ZERO,
            normal: Vec3::Y,
            distance: 0.0,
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
        let max_distance = max_distance.max(0.0);
        let bvh = self.nav_mesh.bvh();
        let candidates = if !bvh.nodes.is_empty() {
            bvh.query_point(pos, max_distance)
        } else {
            (0..self.nav_mesh.polygons().len() as u32).collect()
        };
        if candidates.is_empty() {
            return None;
        }
        let mut best: Option<NavMeshHit3D> = None;
        for poly_index in candidates {
            if let Some(projection) = project_point_to_polygon(&self.nav_mesh, poly_index, pos) {
                let distance = pos.distance(projection.position);
                if distance > max_distance + 1e-5 {
                    continue;
                }
                match &best {
                    Some(existing) if existing.distance <= distance => {}
                    _ => {
                        let area = self
                            .nav_mesh
                            .polygons()
                            .get(poly_index as usize)
                            .map(|p| p.area)
                            .unwrap_or(0);
                        best = Some(NavMeshHit3D {
                            position: projection.position.to_script(),
                            normal: projection.normal.to_script(),
                            distance,
                            polygon_index: poly_index,
                            area: NavAreaId(area),
                        });
                    }
                }
            }
        }
        best
    }

    /// Trace a ray along the navmesh surface. The result is the farthest point
    /// reached and the polygon edge the ray exits through (if any). The XZ
    /// projection of the ray is used; Y values are sampled along the path.
    pub fn raycast(&self, start: Vec3, end: Vec3) -> NavMeshRaycastResult3D {
        let (mut current_poly, projected) = match self.find_nearest_poly(start, default_extents()) {
            Some(hit) => hit,
            None => {
                return NavMeshRaycastResult3D {
                    hit: false,
                    position: start,
                    normal: Vec3::Y,
                    distance: 0.0,
                };
            }
        };

        let polygons = self.nav_mesh.polygons();
        let vertices = self.nav_mesh.vertices();
        let mut current_pos = projected;
        let segment_total = vec2_distance(start, end);

        // Limit the number of polygon crossings to avoid pathological loops.
        let mut visited: HashSet<u32> = HashSet::new();
        for _ in 0..polygons.len().saturating_add(1) {
            visited.insert(current_poly);
            // If the endpoint lies inside the current polygon, the ray reached it.
            if point_in_polygon_xz(&polygons[current_poly as usize], vertices, end) {
                return NavMeshRaycastResult3D {
                    hit: true,
                    position: end,
                    normal: Vec3::Y,
                    distance: vec2_distance(start, end),
                };
            }
            // Otherwise find the edge the ray exits through.
            let exit = polygon_ray_exit(&polygons[current_poly as usize], vertices, current_pos, end);
            match exit {
                Some(exit) => {
                    current_pos = exit.point;
                    let neighbor = exit.neighbor;
                    if neighbor == NavMeshPolygon3D::SENTINEL || visited.contains(&neighbor) {
                        let distance = vec2_distance(start, exit.point);
                        return NavMeshRaycastResult3D {
                            hit: false,
                            position: exit.point,
                            normal: exit.normal,
                            distance,
                        };
                    }
                    current_poly = neighbor;
                }
                None => {
                    // Ray runs parallel to all edges or is degenerate: fall
                    // back to the start position.
                    return NavMeshRaycastResult3D {
                        hit: false,
                        position: current_pos,
                        normal: Vec3::Y,
                        distance: vec2_distance(start, current_pos),
                    };
                }
            }
        }

        NavMeshRaycastResult3D {
            hit: false,
            position: current_pos,
            normal: Vec3::Y,
            distance: segment_total.min(vec2_distance(start, current_pos)),
        }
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
        let extents = extents.abs();
        let bvh = self.nav_mesh.bvh();
        let candidates = if !bvh.nodes.is_empty() {
            bvh.query_aabb(pos - extents, pos + extents)
        } else {
            (0..self.nav_mesh.polygons().len() as u32).collect()
        };
        let mut best: Option<(u32, Vec3, f32)> = None;
        for poly_index in candidates {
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
struct EdgeExit {
    point: Vec3,
    neighbor: u32,
    normal: Vec3,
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
    if point_in_polygon_xz_raw(verts, p) {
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

fn point_in_polygon_xz(poly: &NavMeshPolygon3D, vertices: &[Vec3], point: Vec3) -> bool {
    let verts = active_vertices(poly, vertices);
    if verts.len() < 3 {
        return false;
    }
    point_in_polygon_xz_raw(&verts, (point.x, point.z))
}

fn point_in_polygon_xz_raw(verts: &[Vec3], p: (f32, f32)) -> bool {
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

/// Compute where the ray `start -> end` exits the polygon (in XZ). Returns the
/// exit point, the neighbor polygon across that edge, and the outward normal
/// of the edge (used as the raycast hit normal when the ray leaves the mesh).
fn polygon_ray_exit(poly: &NavMeshPolygon3D, vertices: &[Vec3], start: Vec3, end: Vec3) -> Option<EdgeExit> {
    let verts = active_vertices(poly, vertices);
    let count = verts.len();
    if count < 3 {
        return None;
    }
    let mut best: Option<(f32, EdgeExit)> = None;
    for i in 0..count {
        let a = verts[i];
        let b = verts[(i + 1) % count];
        let neighbor_index = if i < poly.neighbors.len() {
            poly.neighbors[i]
        } else {
            NavMeshPolygon3D::SENTINEL
        };
        if let Some((t, point)) = segment_segment_intersection_xz(start, end, a, b) {
            // Take the intersection that is strictly forward along start->end
            // (t > tiny epsilon) and closest to start.
            if t > 1e-5 && t <= 1.0 + 1e-5 {
                let normal = edge_outward_normal(a, b);
                let candidate = EdgeExit {
                    point,
                    neighbor: neighbor_index,
                    normal,
                };
                match &best {
                    Some((best_t, _)) if *best_t <= t => {}
                    _ => best = Some((t, candidate)),
                }
            }
        }
    }
    best.map(|(_, exit)| exit)
}

fn edge_outward_normal(a: Vec3, b: Vec3) -> Vec3 {
    // For an edge a->b in CCW order, outward normal (in XZ) is (dz, 0, -dx).
    let dx = b.x - a.x;
    let dz = b.z - a.z;
    let n = Vec3::new(dz, 0.0, -dx);
    if n.length_squared() < 1e-12 {
        Vec3::Y
    } else {
        n.normalize()
    }
}

/// 2D segment-segment intersection in XZ. Returns parameter `t` along `p->q`
/// of the intersection and the intersection point.
fn segment_segment_intersection_xz(p: Vec3, q: Vec3, a: Vec3, b: Vec3) -> Option<(f32, Vec3)> {
    let rx = q.x - p.x;
    let rz = q.z - p.z;
    let sx = b.x - a.x;
    let sz = b.z - a.z;
    let denom = rx * sz - rz * sx;
    if denom.abs() < 1e-12 {
        return None;
    }
    let qmpx = a.x - p.x;
    let qmpz = a.z - p.z;
    let t = (qmpx * sz - qmpz * sx) / denom;
    let u = (qmpx * rz - qmpz * rx) / denom;
    if !(-1e-5..=1.0 + 1e-5).contains(&u) {
        return None;
    }
    if !(-1e-5..=1.0 + 1e-5).contains(&t) {
        return None;
    }
    let px = p.x + t * rx;
    let pz = p.z + t * rz;
    let py = p.y + t * (q.y - p.y);
    Some((t, Vec3::new(px, py, pz)))
}

#[cfg(test)]
#[path = "tests/query/mod.rs"]
mod tests;
