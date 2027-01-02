use acacia_core::Vector3;
use acacia_core::engine::{ToGlam, ToScript};
use std::sync::Arc;

use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::{MAX_AREAS, NavAreaId};
use acacia_navigation::area_costs::{AreaCostError, NavAreaCosts};
use acacia_navigation::engine::{area_costs_for_agent, check_area_cost};
use glam::Vec3;
use hashbrown::HashSet;

use crate::NavPath3D;
use crate::nav_mesh::NavMeshPolygon3D;
use crate::query::{NavMeshHit3D, default_extents, sample_mesh};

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
#[non_exhaustive]
pub struct TiledPoly {
    /// Tile the polygon lives in.
    pub tile: TileCoord,
    /// Polygon index inside the tile's mesh.
    pub poly: u32,
}

/// The point of a tiled navmesh found by
/// [`TiledNavMeshQuery::find_nearest_poly`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct TiledNavMeshHit {
    /// The polygon holding [`Self::position`].
    pub poly: TiledPoly,
    /// The point on the navmesh.
    pub position: Vector3,
    /// Distance from the point asked for.
    pub distance: f32,
}

impl TiledNavMeshQuery {
    /// A query over `tiled` with the built-in area costs.
    pub fn new(tiled: Arc<TiledNavMesh>) -> Self {
        Self::with_costs(tiled, &NavAreaCosts::default())
    }

    /// A query over `tiled` with the costs `costs` holds for the agent type the
    /// navmesh was made for.
    pub fn with_costs(tiled: Arc<TiledNavMesh>, costs: &NavAreaCosts) -> Self {
        let agent_type_id = tiled.agent_type_id();
        Self::for_agent(tiled, costs, agent_type_id)
    }

    /// A query over `tiled` with the costs `costs` holds for `agent_type_id`.
    pub(crate) fn for_agent(tiled: Arc<TiledNavMesh>, costs: &NavAreaCosts, agent_type_id: NavAgentTypeId) -> Self {
        Self {
            tiled,
            area_costs: *area_costs_for_agent(costs, agent_type_id),
        }
    }

    /// Override the cost of an area for this query. A cost of 0 blocks the
    /// area; a negative, NaN or infinite one is refused.
    pub fn set_area_cost(&mut self, area: NavAreaId, cost: f32) -> Result<(), AreaCostError> {
        check_area_cost(cost)?;
        self.area_costs[usize::from(area.value())] = cost;
        Ok(())
    }

    /// Current cost for the given area.
    pub fn area_cost(&self, area: NavAreaId) -> f32 {
        self.area_costs[usize::from(area.value())]
    }

    /// Underlying tiled navmesh.
    pub fn tiled(&self) -> &Arc<TiledNavMesh> {
        &self.tiled
    }

    /// Find the nearest polygon (across all loaded tiles) to `pos` within
    /// the supplied extents. Returns `None` when no loaded tile contains a
    /// polygon within range.
    pub fn find_nearest_poly(&self, pos: Vector3, extents: Vector3) -> Option<TiledNavMeshHit> {
        self.nearest_poly_where(pos, extents, |_| true)
    }

    /// The point nearest to `position`, within reach of a path's end points, on
    /// a polygon whose area is not blocked.
    pub(crate) fn nearest_walkable(&self, position: Vector3) -> Option<Vector3> {
        self.nearest_poly_where(position, default_extents().to_script(), |area| {
            self.area_costs.get(usize::from(area)).is_some_and(|cost| *cost > 0.0)
        })
        .map(|hit| hit.position)
    }

    /// [`Self::find_nearest_poly`] over the polygons whose area `accept` takes.
    fn nearest_poly_where(
        &self,
        pos: Vector3,
        extents: Vector3,
        accept: impl Fn(u8) -> bool,
    ) -> Option<TiledNavMeshHit> {
        let extents = extents.abs();
        let candidates = self.tiled.query_tiles_in_aabb(pos - extents, pos + extents);
        let mut best: Option<(TiledPoly, Vec3, f32)> = None;
        for coord in candidates {
            let tile = match self.tiled.tile(coord) {
                Some(t) => t,
                None => continue,
            };
            let nearest = find_nearest_in_tile(&tile, pos.to_glam(), extents.to_glam(), &accept);
            if let Some((poly, proj, d)) = nearest {
                match best {
                    Some((_, _, best_d)) if best_d <= d => {}
                    _ => {
                        best = Some((TiledPoly { tile: coord, poly }, proj, d));
                    }
                }
            }
        }
        best.map(|(poly, position, distance)| TiledNavMeshHit {
            poly,
            position: position.to_script(),
            distance,
        })
    }

    /// Find the nearest point on the loaded tiles to `pos`. Returns `None` if
    /// no point is within `max_distance`.
    pub(crate) fn sample_position(&self, pos: Vector3, max_distance: f32) -> Option<NavMeshHit3D> {
        let reach = Vector3::splat(max_distance.max(0.0));
        self.tiled
            .query_tiles_in_aabb(pos - reach, pos + reach)
            .into_iter()
            .filter_map(|coord| {
                let tile = self.tiled.tile(coord)?;
                sample_mesh(&tile.mesh, pos.to_glam(), max_distance)
            })
            .min_by(|a, b| a.distance.total_cmp(&b.distance))
    }

    /// Whether the loaded tiles lead from `start` to `goal`.
    pub(crate) fn is_reachable(&self, start: Vector3, goal: Vector3) -> bool {
        let extents = default_extents().to_script();
        let (Some(start), Some(goal)) = (
            self.find_nearest_poly(start, extents),
            self.find_nearest_poly(goal, extents),
        ) else {
            return false;
        };
        cross_tile_corridor(
            &self.tiled,
            &self.area_costs,
            start.poly,
            start.position.to_glam(),
            goal.poly,
            goal.position.to_glam(),
        )
        .is_some()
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
        let extents = default_extents().to_script();
        let (Some(start), Some(goal)) = (
            self.find_nearest_poly(start, extents),
            self.find_nearest_poly(goal, extents),
        ) else {
            return NavPath3D::empty();
        };
        let (start_tp, start_pos) = (start.poly, start.position);
        let (goal_tp, goal_pos) = (goal.poly, goal.position);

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
fn find_nearest_in_tile(
    tile: &NavMeshTile,
    pos: Vec3,
    extents: Vec3,
    accept: impl Fn(u8) -> bool,
) -> Option<(u32, Vec3, f32)> {
    let bvh = tile.mesh.bvh();
    let candidates = if !bvh.nodes.is_empty() {
        bvh.query_aabb(pos - extents, pos + extents)
    } else {
        (0..tile.mesh.polygons().len() as u32).collect()
    };
    let mut best: Option<(u32, Vec3, f32)> = None;
    for poly_index in candidates {
        if !tile
            .mesh
            .polygons()
            .get(poly_index as usize)
            .is_some_and(|poly| accept(poly.area))
        {
            continue;
        }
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
