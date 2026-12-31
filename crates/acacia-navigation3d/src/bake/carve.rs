//! Runtime obstacle carving over a baked [`NavMesh3D`].
//!
//! Boundary retriangulation removes each base polygon
//! whose XZ projection overlaps an obstacle footprint AND whose Y range
//! overlaps the obstacle's vertical extent (with a small head-clearance
//! tolerance), the polygon is removed from the carved mesh and replaced
//! with the convex sub-polygons that tile its difference with the
//! union of overlapping obstacle footprints. The difference is
//! computed in the XZ plane with [`acacia_navigation::geometry::subtract`]
//! and partitioned with [`acacia_navigation::geometry::convex_partition`]. Adjacency is
//! reconstructed from scratch across both untouched and retriangulated
//! polygons via [`crate::bake::mesh::build_adjacency`].
//!
//! New vertices introduced by clipping (intersection points between a
//! polygon edge and an obstacle edge, plus obstacle corners that lie
//! inside the polygon) are appended to the navmesh's vertex buffer
//! with the parent polygon's centroid Y value. The XZ position is the
//! actual clip result; the Y is approximated because the detail-mesh
//! sampler still describes the true height field.
//!
//! Polygons that do not overlap any obstacle are carried through with
//! their original vertex indices; their adjacency slots are reset and
//! rebuilt at the end so kept-to-retriangulated edges connect
//! properly. The BVH is rebuilt at the end over the final polygon set.
//!
//! Design rationale: obstacle footprints are conservatively
//! expanded by `agent_radius` upstream in
//! [`crate::obstacle::obstacle_footprint`], so the carved boundary
//! still leaves the agent at least one radius of clearance from the
//! obstacle silhouette.

use acacia_navigation::geometry::{PolygonWithHoles, convex_partition, subtract};
use glam::{Vec2, Vec3};
use hashbrown::HashMap;

use crate::bake::mesh::build_adjacency;
use crate::bvh::NavBvh;
use crate::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use crate::obstacle::ObstacleVolume;

mod geometry;

use geometry::polygon_centroid_y;
pub(crate) use geometry::{polygon_aabb_2d, polygon_overlaps_2d};

/// Y-overlap tolerance applied when comparing an obstacle's vertical
/// extent against a polygon's Y range. The value matches a default
/// `agent_height / 2` rounded to a friendly meter: a 2m-tall humanoid
/// still bumps its head on an obstacle whose footprint is up to 1m above
/// the floor, so we treat polygons within 1m of the obstacle's vertical
/// span as candidates for carving.
const Y_OVERLAP_TOLERANCE: f32 = 1.0;

/// Tolerance for snapping a clip-generated vertex onto an existing
/// vertex in the navmesh's vertex buffer.
const VERTEX_SNAP_EPS: f32 = 1e-3;
const VERTEX_SNAP_EPS_SQ: f32 = VERTEX_SNAP_EPS * VERTEX_SNAP_EPS;

/// Side of a [`SnapVertices`] grid cell. Wider than [`VERTEX_SNAP_EPS`], so
/// two vertices that snap together are in the same cell or in adjacent ones.
const SNAP_CELL: f64 = 4.0 * VERTEX_SNAP_EPS as f64;

/// Carve a baked navmesh by clipping every polygon whose XZ projection
/// overlaps any of `obstacles` AND whose Y range overlaps the obstacle's
/// vertical extent (with [`Y_OVERLAP_TOLERANCE`] head clearance) against
/// the union of overlapping obstacle footprints. Affected polygons are
/// replaced with the convex sub-polygons of their difference; polygons
/// with no overlap are carried over unchanged. Adjacency is rebuilt
/// from scratch on the final polygon set.
///
/// Detail mesh and off-mesh links are carried over unchanged; downstream
/// queries skip detail data for retriangulated polygons because the
/// polygon array's vertex indices no longer line up with the original
/// detail-mesh triangles. `max_verts_per_poly` is clamped to `[3, 6]`.
pub(crate) fn carve_nav_mesh(base: &NavMesh3D, obstacles: &[ObstacleVolume], max_verts_per_poly: u8) -> NavMesh3D {
    // Early-out: no obstacles means an identity carve. Clone the base mesh
    // and return; caller treats this as "no carved variant needed".
    if obstacles.is_empty() {
        return base.clone();
    }

    let base_polygons = base.polygons();
    let base_vertices = base.vertices();
    let base_area_ids = base.area_ids();

    // Precompute obstacle AABBs in the XZ plane for the BVH pre-filter.
    let obstacle_aabbs: Vec<(Vec2, Vec2)> = obstacles.iter().map(|o| polygon_aabb_2d(&o.footprint_xz)).collect();

    // For each base polygon, collect the indices of obstacles that overlap
    // it on both XZ (SAT) and Y (range test). Polygons with an empty
    // overlap list are carried through unchanged; polygons with at least
    // one overlap are clipped and retriangulated.
    let bvh = base.bvh();
    let bvh_empty = bvh.nodes.is_empty();
    let mut polygon_obstacles: Vec<Vec<usize>> = vec![Vec::new(); base_polygons.len()];

    if bvh_empty || obstacles.len() > base_polygons.len() {
        // Brute-force fallback: dense obstacle set or empty BVH.
        for (pi, poly) in base_polygons.iter().enumerate() {
            collect_overlapping_obstacles(
                poly,
                base_vertices,
                obstacles,
                &obstacle_aabbs,
                &mut polygon_obstacles[pi],
            );
        }
    } else {
        // BVH-driven path: for each obstacle, ask the BVH for candidate
        // polygons, then Y-filter and SAT-test them.
        for (oi, obstacle) in obstacles.iter().enumerate() {
            let (omin, omax) = obstacle_aabbs[oi];
            let mn = Vec3::new(omin.x, obstacle.y_min - Y_OVERLAP_TOLERANCE, omin.y);
            let mx = Vec3::new(omax.x, obstacle.y_max + Y_OVERLAP_TOLERANCE, omax.y);
            let candidates = bvh.query_aabb(mn, mx);
            for poly_idx in candidates {
                let pi = poly_idx as usize;
                if pi >= base_polygons.len() {
                    continue;
                }
                // Y-range filter using exact polygon vertex bounds.
                let (poly_y_min, poly_y_max) = polygon_y_range(&base_polygons[pi], base_vertices);
                if !y_ranges_overlap(obstacle.y_min, obstacle.y_max, poly_y_min, poly_y_max) {
                    continue;
                }
                let poly_xz = polygon_xz(&base_polygons[pi], base_vertices);
                if poly_xz.len() < 3 {
                    continue;
                }
                if polygon_overlaps_2d(&poly_xz, &obstacle.footprint_xz) && !polygon_obstacles[pi].contains(&oi) {
                    polygon_obstacles[pi].push(oi);
                }
            }
        }
    }

    // Build the carved polygon set. Start with the base vertex buffer; new
    // vertices introduced by clipping are appended (and deduped against
    // existing ones within VERTEX_SNAP_EPS).
    let mut new_vertices = SnapVertices::new(base_vertices.to_vec());
    let mut new_polygons: Vec<NavMeshPolygon3D> = Vec::with_capacity(base_polygons.len());
    let mut new_area_ids: Vec<u8> = Vec::with_capacity(base_polygons.len());

    for (pi, poly) in base_polygons.iter().enumerate() {
        let overlapping = &polygon_obstacles[pi];
        let area = *base_area_ids.get(pi).unwrap_or(&0);
        if overlapping.is_empty() {
            // No overlap: keep polygon as-is, but reset adjacency (rebuilt
            // at the end across the entire final polygon set).
            let mut clone = poly.clone();
            clone.neighbors = [NavMeshPolygon3D::SENTINEL; 6];
            new_polygons.push(clone);
            new_area_ids.push(area);
            continue;
        }

        let poly_xz = polygon_xz(poly, base_vertices);
        if poly_xz.len() < 3 {
            continue;
        }
        // Use the polygon's centroid Y for the retriangulated pieces. The
        // detail-mesh sampler still describes the true height field; the
        // polygon-mesh Y is only used for sampling fallbacks.
        let poly_y = polygon_centroid_y(poly, base_vertices);

        let obstacle_shapes: Vec<PolygonWithHoles> = overlapping
            .iter()
            .map(|&i| PolygonWithHoles::simple(obstacles[i].footprint_xz.clone()))
            .collect();
        let difference = subtract(&[PolygonWithHoles::simple(poly_xz.clone())], &obstacle_shapes);
        let pieces = convex_partition(&difference, max_verts_per_poly.clamp(3, 6) as usize);
        if pieces.is_empty() {
            // Polygon entirely consumed by obstacles. Drop.
            continue;
        }
        // Defensive: if a single piece equals the input polygon (no clip
        // intersection), retain the original vertex indices so we don't
        // perturb the vertex buffer for a no-op carve.
        if pieces.len() == 1 && polygons_equal_xz(&pieces[0], &poly_xz, VERTEX_SNAP_EPS) {
            let mut clone = poly.clone();
            clone.neighbors = [NavMeshPolygon3D::SENTINEL; 6];
            new_polygons.push(clone);
            new_area_ids.push(area);
            continue;
        }
        for piece in pieces {
            let mut outline: Vec<u32> = Vec::with_capacity(piece.len());
            for v in &piece {
                let world = Vec3::new(v.x, poly_y, v.y);
                let idx = new_vertices.intern(world);
                if outline.last() != Some(&idx) {
                    outline.push(idx);
                }
            }
            // Drop a wrap-around duplicate.
            if outline.len() >= 2 && outline.first() == outline.last() {
                outline.pop();
            }
            if outline.len() < 3 {
                continue;
            }
            let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
            vertex_indices[..outline.len()].copy_from_slice(&outline);
            new_polygons.push(NavMeshPolygon3D {
                vertex_indices,
                neighbors: [NavMeshPolygon3D::SENTINEL; 6],
                vertex_count: outline.len() as u8,
                area,
            });
            new_area_ids.push(area);
        }
    }

    // Repair T-junctions: any polygon edge crossing a vertex used by a
    // retriangulated neighbor's edge needs that vertex inserted into
    // its own vertex list, so `build_adjacency` can match the split
    // edges. Without this, an unchanged cell adjacent to a clipped
    // cell would see SENTINEL on the shared edge because the slab
    // boundary contains a vertex the unchanged cell does not.
    let new_vertices = new_vertices.vertices;
    repair_t_junctions(&mut new_polygons, &new_vertices);

    // Rebuild adjacency across untouched and partitioned polygons.
    build_adjacency(&mut new_polygons);

    // Rebuild the BVH over the carved polygons. Vertices appended during
    // clipping are now indexable; orphan vertices left over from polygons
    // that were entirely consumed are harmless (BVH builds from polygon
    // bounds only).
    let new_bvh = NavBvh::build(&new_polygons, &new_vertices);

    NavMesh3D::from_baked(
        base.agent_type_id(),
        new_vertices,
        new_polygons,
        new_area_ids,
        base.detail_vertices().to_vec(),
        base.detail_triangles().to_vec(),
        base.off_mesh_links().to_vec(),
        new_bvh,
        base.bounds(),
    )
}

/// Collect indices of obstacles whose XZ footprint and Y range overlap
/// `poly`. Pre-filtered via AABB (XZ) and Y-range before falling back
/// to the SAT overlap test.
fn collect_overlapping_obstacles(
    poly: &NavMeshPolygon3D,
    vertices: &[Vec3],
    obstacles: &[ObstacleVolume],
    obstacle_aabbs: &[(Vec2, Vec2)],
    out: &mut Vec<usize>,
) {
    let poly_xz = polygon_xz(poly, vertices);
    if poly_xz.len() < 3 {
        return;
    }
    let (pmin, pmax) = polygon_aabb_2d(&poly_xz);
    let (poly_y_min, poly_y_max) = polygon_y_range(poly, vertices);
    for (i, obstacle) in obstacles.iter().enumerate() {
        let (omin, omax) = obstacle_aabbs[i];
        if pmax.x < omin.x - 1e-5 || pmin.x > omax.x + 1e-5 || pmax.y < omin.y - 1e-5 || pmin.y > omax.y + 1e-5 {
            continue;
        }
        if !y_ranges_overlap(obstacle.y_min, obstacle.y_max, poly_y_min, poly_y_max) {
            continue;
        }
        if polygon_overlaps_2d(&poly_xz, &obstacle.footprint_xz) {
            out.push(i);
        }
    }
}

/// The vertex buffer of a carve with a grid over XZ, so a clipped vertex
/// finds the vertex it snaps onto without reading the whole buffer.
struct SnapVertices {
    vertices: Vec<Vec3>,
    /// The indices of the vertices in each grid cell.
    cells: HashMap<(i64, i64), Vec<u32>>,
}

impl SnapVertices {
    fn new(vertices: Vec<Vec3>) -> Self {
        let mut cells: HashMap<(i64, i64), Vec<u32>> = HashMap::with_capacity(vertices.len());
        for (index, vertex) in vertices.iter().enumerate() {
            cells.entry(Self::cell(*vertex)).or_default().push(index as u32);
        }
        Self { vertices, cells }
    }

    fn cell(vertex: Vec3) -> (i64, i64) {
        (
            (f64::from(vertex.x) / SNAP_CELL).floor() as i64,
            (f64::from(vertex.z) / SNAP_CELL).floor() as i64,
        )
    }

    /// Find or append `v` (XZ + Y, snapping XZ on [`VERTEX_SNAP_EPS`]) and
    /// return its index: the lowest one of the vertices it snaps onto. The
    /// Y value is only considered for new vertices -- snapping reuses the
    /// existing Y.
    fn intern(&mut self, v: Vec3) -> u32 {
        let (cell_x, cell_z) = Self::cell(v);
        let mut snapped: Option<u32> = None;
        for x in [cell_x.saturating_sub(1), cell_x, cell_x.saturating_add(1)] {
            for z in [cell_z.saturating_sub(1), cell_z, cell_z.saturating_add(1)] {
                for &index in self.cells.get(&(x, z)).map_or(&[][..], Vec::as_slice) {
                    let existing = self.vertices[index as usize];
                    let dx = existing.x - v.x;
                    let dz = existing.z - v.z;
                    if dx * dx + dz * dz < VERTEX_SNAP_EPS_SQ && snapped.is_none_or(|lowest| index < lowest) {
                        snapped = Some(index);
                    }
                }
            }
        }
        if let Some(index) = snapped {
            return index;
        }
        let index = self.vertices.len() as u32;
        self.vertices.push(v);
        self.cells.entry((cell_x, cell_z)).or_default().push(index);
        index
    }
}

/// Repair T-junctions across the polygon set: for every edge of every
/// polygon, look for vertices in the global buffer that lie strictly
/// between the edge endpoints (within [`VERTEX_SNAP_EPS`]) and insert
/// them into the polygon's vertex list. Without this pass, a clipped
/// cell can have a vertex on an unchanged neighbor's edge, and
/// [`build_adjacency`] would fail to wire the two together because
/// the unchanged neighbor's edge spans a single longer segment while
/// the clipped cell's edges are split at the T-junction.
///
/// Polygons that would grow beyond 6 vertices keep their original
/// vertex list; the corresponding adjacency edge stays a border. This
/// is a graceful degradation -- it can over-restrict the corridor
/// width slightly but never introduces incorrect topology.
/// Maximum vertical distance between a candidate T-junction vertex
/// and the edge it would be inserted into. Beyond this, vertices on
/// different floors are not considered the same point even if their
/// XZ projection coincides. The threshold matches a typical
/// `cell_height` rounded up so spans within one voxel still match.
const T_JUNCTION_Y_TOLERANCE: f32 = 0.5;

pub(super) fn repair_t_junctions_pub(polygons: &mut [NavMeshPolygon3D], vertices: &[Vec3]) {
    repair_t_junctions(polygons, vertices);
}

/// A vertex an edge may pass through: its index, then x, y and z.
type Candidate = (u32, f32, f32, f32);

fn repair_t_junctions(polygons: &mut [NavMeshPolygon3D], vertices: &[Vec3]) {
    // Collect a list of (index, x, y, z) for every vertex actively
    // used by some polygon. Orphan vertices (e.g. left over from
    // polygons entirely consumed by carving) are excluded because
    // inserting an orphan would not help adjacency. Y is captured so
    // we can reject candidates on a different floor.
    let mut used = vec![false; vertices.len()];
    for poly in polygons.iter() {
        let take = poly.vertex_count.min(6) as usize;
        for &vi in poly.vertex_indices.iter().take(take) {
            if vi == NavMeshPolygon3D::SENTINEL {
                continue;
            }
            if let Some(slot) = used.get_mut(vi as usize) {
                *slot = true;
            }
        }
    }
    // Sorted by x, so an edge reads only the candidates inside its x range.
    // A candidate with no x order is inside every range.
    let (mut candidates, unordered): (Vec<Candidate>, Vec<Candidate>) = used
        .iter()
        .enumerate()
        .filter_map(|(i, u)| {
            if *u {
                let v = vertices.get(i)?;
                Some((i as u32, v.x, v.y, v.z))
            } else {
                None
            }
        })
        .partition(|candidate| !candidate.1.is_nan());
    candidates.sort_by(|a, b| a.1.total_cmp(&b.1));

    // For each polygon, walk its edges and insert any candidate vertex
    // that lies strictly between the endpoints. Edges go from
    // `vertex_indices[e]` to `vertex_indices[(e + 1) % n]`.
    for poly in polygons.iter_mut() {
        let n = poly.vertex_count as usize;
        if n == 0 {
            continue;
        }
        let mut new_outline: Vec<u32> = Vec::with_capacity(n + 4);
        for e in 0..n {
            let v0_idx = poly.vertex_indices[e];
            let v1_idx = poly.vertex_indices[(e + 1) % n];
            if v0_idx == NavMeshPolygon3D::SENTINEL || v1_idx == NavMeshPolygon3D::SENTINEL {
                continue;
            }
            new_outline.push(v0_idx);
            let v0 = match vertices.get(v0_idx as usize) {
                Some(v) => *v,
                None => continue,
            };
            let v1 = match vertices.get(v1_idx as usize) {
                Some(v) => *v,
                None => continue,
            };
            let dx = v1.x - v0.x;
            let dz = v1.z - v0.z;
            let len_sq = dx * dx + dz * dz;
            if len_sq < VERTEX_SNAP_EPS_SQ {
                continue;
            }
            let inv_len_sq = 1.0 / len_sq;
            // Pre-filter candidates by edge AABB (saves work for long
            // polygon edges in a large vertex buffer).
            let (ex_min, ex_max) = if dx >= 0.0 {
                (v0.x - VERTEX_SNAP_EPS, v1.x + VERTEX_SNAP_EPS)
            } else {
                (v1.x - VERTEX_SNAP_EPS, v0.x + VERTEX_SNAP_EPS)
            };
            let (ez_min, ez_max) = if dz >= 0.0 {
                (v0.z - VERTEX_SNAP_EPS, v1.z + VERTEX_SNAP_EPS)
            } else {
                (v1.z - VERTEX_SNAP_EPS, v0.z + VERTEX_SNAP_EPS)
            };
            // Y of the edge midpoint: candidates whose Y is far from
            // this value are on a different floor and must not be
            // inserted.
            let edge_y_mid = 0.5 * (v0.y + v1.y);
            // Gather (t, idx) for candidates on this edge.
            let mut hits: Vec<(f32, u32)> = Vec::new();
            let first = candidates.partition_point(|candidate| candidate.1 < ex_min);
            let end = candidates.partition_point(|candidate| candidate.1 <= ex_max || ex_max.is_nan());
            let in_x_range = candidates.get(first..end).unwrap_or(&[]);
            for &(ci, cx, cy, cz) in in_x_range.iter().chain(&unordered) {
                if ci == v0_idx || ci == v1_idx {
                    continue;
                }
                if cx < ex_min || cx > ex_max || cz < ez_min || cz > ez_max {
                    continue;
                }
                if (cy - edge_y_mid).abs() > T_JUNCTION_Y_TOLERANCE {
                    continue;
                }
                // Project candidate onto the edge: t = ((c - v0) . (v1
                // - v0)) / |v1 - v0|^2.
                let pcx = cx - v0.x;
                let pcz = cz - v0.z;
                let t = (pcx * dx + pcz * dz) * inv_len_sq;
                if t <= VERTEX_SNAP_EPS || t >= 1.0 - VERTEX_SNAP_EPS {
                    continue; // at or near an endpoint -> not a T-junction
                }
                // Perpendicular distance from edge in XZ.
                let proj_x = v0.x + t * dx;
                let proj_z = v0.z + t * dz;
                let pdx = cx - proj_x;
                let pdz = cz - proj_z;
                if pdx * pdx + pdz * pdz > VERTEX_SNAP_EPS_SQ {
                    continue;
                }
                hits.push((t, ci));
            }
            // Hits tied along the edge stay in vertex order.
            hits.sort_unstable_by_key(|hit| hit.1);
            hits.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            for (_, idx) in hits {
                // Avoid inserting the same vertex twice (e.g. two
                // candidates coinciding to within epsilon).
                if new_outline.last() != Some(&idx) {
                    new_outline.push(idx);
                }
            }
        }
        if new_outline.is_empty() {
            continue;
        }
        // Drop wrap-around duplicate.
        if new_outline.len() > 1 && new_outline.first() == new_outline.last() {
            new_outline.pop();
        }
        if new_outline.len() <= n {
            // No vertices inserted; preserve the original layout.
            continue;
        }
        if new_outline.len() > 6 {
            // Over budget. Leave the polygon untouched; adjacency on
            // the affected edges stays a border. Authored footprints rarely
            // produce more than one
            // T-junction per edge.
            continue;
        }
        // Apply the new outline.
        poly.vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
        poly.neighbors = [NavMeshPolygon3D::SENTINEL; 6];
        for (slot, &vi) in new_outline.iter().enumerate() {
            poly.vertex_indices[slot] = vi;
        }
        poly.vertex_count = new_outline.len() as u8;
    }
}

/// Whether two XZ polygons are vertex-for-vertex equal within `eps`,
/// independent of starting index but assuming the same winding. Used
/// as a fast path so an obstacle that doesn't actually trim a polygon
/// leaves the polygon's vertex indices untouched.
fn polygons_equal_xz(a: &[Vec2], b: &[Vec2], eps: f32) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let n = a.len();
    let eps_sq = eps * eps;
    'outer: for start in 0..n {
        for i in 0..n {
            let av = a[(start + i) % n];
            let bv = b[i];
            let dx = av.x - bv.x;
            let dy = av.y - bv.y;
            if dx * dx + dy * dy > eps_sq {
                continue 'outer;
            }
        }
        return true;
    }
    false
}

/// Project a polygon onto the XZ plane, returning its active vertices in
/// the original winding order. Sentinel slots and out-of-range indices are
/// skipped.
fn polygon_xz(poly: &NavMeshPolygon3D, vertices: &[Vec3]) -> Vec<Vec2> {
    let take = poly.vertex_count.min(6) as usize;
    let mut out = Vec::with_capacity(take);
    for &vi in poly.vertex_indices.iter().take(take) {
        if vi == NavMeshPolygon3D::SENTINEL {
            continue;
        }
        if let Some(v) = vertices.get(vi as usize) {
            out.push(Vec2::new(v.x, v.z));
        }
    }
    out
}

/// World-space Y range `(y_min, y_max)` of a polygon's active vertices.
/// Returns `(0, 0)` for degenerate polygons -- callers must already have
/// filtered those out before calling carve helpers.
fn polygon_y_range(poly: &NavMeshPolygon3D, vertices: &[Vec3]) -> (f32, f32) {
    let take = poly.vertex_count.min(6) as usize;
    let mut y_min = f32::INFINITY;
    let mut y_max = f32::NEG_INFINITY;
    for &vi in poly.vertex_indices.iter().take(take) {
        if vi == NavMeshPolygon3D::SENTINEL {
            continue;
        }
        if let Some(v) = vertices.get(vi as usize) {
            if v.y < y_min {
                y_min = v.y;
            }
            if v.y > y_max {
                y_max = v.y;
            }
        }
    }
    if !y_min.is_finite() || !y_max.is_finite() {
        (0.0, 0.0)
    } else {
        (y_min, y_max)
    }
}

/// True iff `[a_min, a_max]` overlaps `[b_min, b_max]` after expanding `a`
/// by [`Y_OVERLAP_TOLERANCE`] in both directions. The tolerance models
/// head-clearance: an obstacle at floor 1 must still influence polygons
/// hovering up to `Y_OVERLAP_TOLERANCE` meters above its top.
fn y_ranges_overlap(a_min: f32, a_max: f32, b_min: f32, b_max: f32) -> bool {
    let expanded_a_min = a_min - Y_OVERLAP_TOLERANCE;
    let expanded_a_max = a_max + Y_OVERLAP_TOLERANCE;
    !(expanded_a_max < b_min || b_max < expanded_a_min)
}

#[cfg(test)]
#[path = "../tests/bake/carve/mod.rs"]
mod tests;
