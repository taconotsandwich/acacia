use acacia_core::Vector3;
use acacia_core::engine::{ToGlam, ToScript};
use std::sync::Arc;

use acacia_navigation::area::{MAX_AREAS, NavAreaId};
use glam::Vec3;
use hashbrown::HashSet;

use crate::NavPath3D;
use crate::nav_mesh::NavMeshPolygon3D;

use super::TileCoord;
use super::format::NavMeshTile;
use super::mesh::{TiledNavMesh, TiledNavMeshInner};
use super::path::{cross_tile_corridor, smooth_cross_tile_corridor};
use super::tile_bvh::TileBvh;

impl TiledNavMeshInner {
    pub(super) fn rebuild_tile_bvh(&mut self) {
        let entries: Vec<(TileCoord, Vec3, Vec3)> = self
            .tiles
            .iter()
            .map(|(coord, tile)| (*coord, tile.tile_aabb.0, tile.tile_aabb.1))
            .collect();
        self.tile_bvh = TileBvh::build(entries);
    }
}

// =========================================================================
// Cross-tile A* + funnel
// =========================================================================

/// Query engine over a [`TiledNavMesh`]. Mirrors the [`NavMeshQuery3D`] surface:
/// path-find, sample-position, nearest-poly, and AABB queries. Multiple
/// queries can run concurrently on a shared `Arc<TiledNavMesh>`.
pub struct TiledNavMeshQuery {
    tiled: Arc<TiledNavMesh>,
    area_costs: [f32; MAX_AREAS],
}

/// A polygon located inside a specific tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TiledPoly {
    /// Tile the polygon lives in.
    pub tile: TileCoord,
    /// Polygon index inside the tile's mesh.
    pub poly: u32,
}

impl TiledNavMeshQuery {
    /// Construct a query engine over the given tiled navmesh.
    pub fn new(tiled: Arc<TiledNavMesh>) -> Self {
        let mut area_costs = [1.0; MAX_AREAS];
        area_costs[acacia_navigation::area::AREA_WALKABLE as usize] = acacia_navigation::area::COST_WALKABLE;
        area_costs[acacia_navigation::area::AREA_NOT_WALKABLE as usize] = acacia_navigation::area::COST_NOT_WALKABLE;
        area_costs[acacia_navigation::area::AREA_JUMP as usize] = acacia_navigation::area::COST_JUMP;
        Self { tiled, area_costs }
    }

    /// Override the cost for an area.
    pub fn set_area_cost(&mut self, area: NavAreaId, cost: f32) {
        let idx = usize::from(area.0);
        if idx < MAX_AREAS {
            self.area_costs[idx] = cost;
        }
    }

    /// Current cost for the given area.
    pub fn area_cost(&self, area: NavAreaId) -> f32 {
        let idx = usize::from(area.0);
        if idx < MAX_AREAS { self.area_costs[idx] } else { 0.0 }
    }

    /// Underlying tiled navmesh.
    pub fn tiled(&self) -> &Arc<TiledNavMesh> {
        &self.tiled
    }

    /// Find the nearest polygon (across all loaded tiles) to `pos` within
    /// the supplied extents. Returns the located polygon + the projected
    /// position. Returns `None` when no loaded tile contains a polygon
    /// within range.
    pub fn find_nearest_poly(&self, pos: Vector3, extents: Vector3) -> Option<(TiledPoly, Vector3)> {
        let extents = extents.abs();
        let candidates = self.tiled.query_tiles_in_aabb(pos - extents, pos + extents);
        let mut best: Option<(TiledPoly, Vec3, f32)> = None;
        for coord in candidates {
            let tile = match self.tiled.tile(coord) {
                Some(t) => t,
                None => continue,
            };
            let nearest = find_nearest_in_tile(&tile, pos.to_glam(), extents.to_glam());
            if let Some((poly, proj, d)) = nearest {
                match best {
                    Some((_, _, best_d)) if best_d <= d => {}
                    _ => {
                        best = Some((TiledPoly { tile: coord, poly }, proj, d));
                    }
                }
            }
        }
        best.map(|(t, p, _)| (t, p.to_script()))
    }

    /// Find a path between two world positions across the loaded tiles.
    /// Returns [`NavPath3D::empty`] when no path exists or either endpoint sits
    /// in unloaded territory.
    ///
    /// Every distinct tile the corridor passes through is reported as
    /// recently-accessed to the [`TiledNavMesh`] streaming subsystem, so the
    /// LRU eviction pass in [`TiledNavMesh::tick_streaming`] never drops a
    /// tile that an agent is actively traversing -- not just the start/goal
    /// endpoints, but every middle-of-corridor tile too. The bumps run in
    /// a single batched lock acquisition.
    pub fn find_path(&self, start: Vector3, goal: Vector3) -> NavPath3D {
        let extents = Vec3::new(2.0, 4.0, 2.0);
        let (start_tp, start_pos) = match self.find_nearest_poly(start, extents.to_script()) {
            Some(v) => v,
            None => return NavPath3D::empty(),
        };
        let (goal_tp, goal_pos) = match self.find_nearest_poly(goal, extents.to_script()) {
            Some(v) => v,
            None => return NavPath3D::empty(),
        };

        let corridor = match cross_tile_corridor(
            &self.tiled,
            &self.area_costs,
            start_tp,
            start_pos.to_glam(),
            goal_tp,
            goal_pos.to_glam(),
        ) {
            Some(c) => c,
            None => {
                // Pathfind failed, but the endpoint tiles are still in
                // active use -- bump them so concurrent streaming ticks
                // do not evict them under us.
                self.tiled.touch_streaming_lru_batch([start_tp.tile, goal_tp.tile]);
                return NavPath3D::empty();
            }
        };
        if corridor.polygons.is_empty() {
            self.tiled.touch_streaming_lru_batch([start_tp.tile, goal_tp.tile]);
            return NavPath3D::empty();
        }

        // Bump LRU for every distinct tile in the corridor. A long
        // stationary traversal would otherwise let the eviction pass drop
        // middle-of-corridor tiles that have not been individually queried.
        // The HashSet de-duplicates same-tile streaks before we touch the
        // shared map.
        let mut touched: HashSet<TileCoord> = HashSet::new();
        touched.insert(start_tp.tile);
        touched.insert(goal_tp.tile);
        for poly in &corridor.polygons {
            touched.insert(poly.tile);
        }
        self.tiled.touch_streaming_lru_batch(touched);

        // Funnel smoothing across tiles. Reuses the same SSFA loop as the
        // single-mesh case by building a synthetic flat mesh that
        // concatenates the cross-tile vertices.
        smooth_cross_tile_corridor(&self.tiled, &corridor, start_pos.to_glam(), goal_pos.to_glam())
    }
}

/// Find the nearest polygon in a single tile to `pos` within `extents`.
/// Mirrors the per-mesh logic in [`NavMeshQuery3D::find_nearest_poly`].
fn find_nearest_in_tile(tile: &NavMeshTile, pos: Vec3, extents: Vec3) -> Option<(u32, Vec3, f32)> {
    let bvh = tile.mesh.bvh();
    let candidates = if !bvh.nodes.is_empty() {
        bvh.query_aabb(pos - extents, pos + extents)
    } else {
        (0..tile.mesh.polygons().len() as u32).collect()
    };
    let mut best: Option<(u32, Vec3, f32)> = None;
    for poly_index in candidates {
        let projection = match project_point_to_polygon_tile(tile, poly_index, pos) {
            Some(p) => p,
            None => continue,
        };
        let d = pos.distance(projection);
        let dxyz = (projection - pos).abs();
        if dxyz.x > extents.x + 1e-5 || dxyz.y > extents.y + 1e-5 || dxyz.z > extents.z + 1e-5 {
            continue;
        }
        match best {
            Some((_, _, best_d)) if best_d <= d => {}
            _ => best = Some((poly_index, projection, d)),
        }
    }
    best
}

fn project_point_to_polygon_tile(tile: &NavMeshTile, poly_index: u32, pos: Vec3) -> Option<Vec3> {
    let polygons = tile.mesh.polygons();
    let vertices = tile.mesh.vertices();
    let idx = poly_index as usize;
    if idx >= polygons.len() {
        return None;
    }
    let poly = &polygons[idx];
    let verts: Vec<Vec3> = active_vertices(poly, vertices);
    if verts.len() < 3 {
        return None;
    }
    let target = (pos.x, pos.z);
    let (clamped, _inside) = clamp_point_to_polygon_xz(&verts, target);
    let normal = polygon_normal(&verts);
    let v0 = verts[0];
    let py = if normal.y.abs() > 1e-6 {
        v0.y - (normal.x * (clamped.0 - v0.x) + normal.z * (clamped.1 - v0.z)) / normal.y
    } else {
        verts.iter().map(|v| v.y).sum::<f32>() / verts.len() as f32
    };
    Some(Vec3::new(clamped.0, py, clamped.1))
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

fn point_in_polygon_xz_raw(verts: &[Vec3], p: (f32, f32)) -> bool {
    let (px, pz) = p;
    let mut inside = false;
    let n = verts.len();
    let mut j = n - 1;
    for i in 0..n {
        let xi = verts[i].x;
        let zi = verts[i].z;
        let xj = verts[j].x;
        let zj = verts[j].z;
        let intersects = ((zi > pz) != (zj > pz)) && (px < (xj - xi) * (pz - zi) / (zj - zi) + xi);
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
