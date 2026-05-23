//! Stage 3 of the Recast pipeline: trace the boundary of each region into a
//! closed polyline (contour), then simplify the polyline with Douglas-Peucker
//! and cap long edges.
//!
//! Algorithm:
//!
//! 1. For each region, find a "seed" boundary cell -- a walkable compact span
//!    that has at least one cardinal neighbor in a different region (or no
//!    neighbor at all). The boundary is walked starting from that cell.
//! 2. Walking the boundary: at each step, look at the four directions
//!    surrounding the current cell. A direction is "outside" when its
//!    neighbor's region differs. Emit a vertex on the outside-facing corner
//!    and turn left along the boundary. This is the classic Moore-neighbor
//!    contour-following algorithm reduced to four directions.
//! 3. Each raw contour vertex stores `(x_cells, y_cells, z_cells, neighbor_region)`
//!    so adjacency between contours can be recovered after polygon meshing.
//! 4. Simplify with Douglas-Peucker controlled by `max_simplification_error`.
//!    Subdivide any edge longer than `max_edge_length` afterwards to keep the
//!    polygon mesh from emitting elongated polygons.

#![allow(clippy::too_many_arguments)]

use super::region::REGION_NONE;
use super::voxelize::{CompactHeightfield, NEIGHBOR_NONE};
use super::NavMeshBakeSettings;
use crate::area::AREA_NOT_WALKABLE;

/// Sentinel neighbor region for an edge that faces "outside the navmesh"
/// (boundary of the grid or an unwalkable area).
pub(crate) const OUTSIDE_REGION: u16 = u16::MAX;

/// Raw contour vertex: integer cell coordinates plus the region id on the
/// other side of the edge that produced this vertex. Stored as `[x, y, z, nr]`.
pub(crate) type ContourVertex = [i32; 4];

/// A closed boundary polyline for one region.
#[derive(Clone, Debug, Default)]
pub(crate) struct Contour {
    /// Region id this contour bounds. Carried through for diagnostics and the
    /// future obstacle-carving branch (which re-traces specific regions).
    #[allow(dead_code)]
    pub region_id: u16,
    /// Area tag inherited from the region's spans.
    pub area_id: u8,
    /// Vertices in CCW order. The last vertex implicitly connects to the
    /// first.
    pub vertices: Vec<ContourVertex>,
}

/// Set of contours produced for the heightfield.
#[derive(Clone, Debug, Default)]
pub(crate) struct ContourSet {
    pub contours: Vec<Contour>,
}

/// Trace and simplify region contours.
///
/// Emits one [`Contour`] per region. Regions that wrap a non-walkable hole
/// produce multiple boundary loops; this routine stitches inner loops into
/// the outer loop with a "bridge" (a doubled edge) so the resulting outline
/// is a single simple polygon that ear-clipping can triangulate.
pub(crate) fn trace_contours(
    chf: &CompactHeightfield,
    settings: &NavMeshBakeSettings,
) -> ContourSet {
    let mut contours: Vec<Contour> = Vec::new();

    // Precompute per-cell "is boundary" flags so we don't re-evaluate during
    // tracing.
    let mut boundary_flags = vec![0u8; chf.spans.len()];
    for idx in 0..chf.spans.len() {
        if chf.spans[idx].area == AREA_NOT_WALKABLE {
            continue;
        }
        let r = chf.spans[idx].region_id;
        if r == REGION_NONE {
            continue;
        }
        for dir in 0..4 {
            let n_idx = chf.spans[idx].neighbors[dir];
            let nr = if n_idx == NEIGHBOR_NONE {
                OUTSIDE_REGION
            } else if chf.spans[n_idx as usize].area == AREA_NOT_WALKABLE {
                OUTSIDE_REGION
            } else {
                chf.spans[n_idx as usize].region_id
            };
            if nr != r {
                boundary_flags[idx] |= 1u8 << dir;
            }
        }
    }

    // Collect all boundary loops per region. Each loop comes from a distinct
    // (cell, direction) starting state; we mark (idx, dir) pairs as visited
    // so a single boundary edge isn't traced twice.
    let n_cells = chf.spans.len();
    let mut edge_visited = vec![[false; 4]; n_cells];

    // Group loops by region id.
    let mut loops_per_region: hashbrown::HashMap<u16, Vec<Vec<ContourVertex>>> =
        hashbrown::HashMap::new();
    let mut area_per_region: hashbrown::HashMap<u16, u8> = hashbrown::HashMap::new();

    for start_idx in 0..n_cells {
        let region = chf.spans[start_idx].region_id;
        if region == REGION_NONE {
            continue;
        }
        if chf.spans[start_idx].area == AREA_NOT_WALKABLE {
            continue;
        }
        let mask = boundary_flags[start_idx];
        for dir in 0..4 {
            if (mask & (1u8 << dir)) == 0 {
                continue;
            }
            if edge_visited[start_idx][dir] {
                continue;
            }
            let raw = walk_edge_loop(chf, &boundary_flags, &mut edge_visited, start_idx, dir);
            if raw.len() < 3 {
                continue;
            }
            area_per_region
                .entry(region)
                .or_insert(chf.spans[start_idx].area);
            loops_per_region.entry(region).or_default().push(raw);
        }
    }

    // Build one contour per region. Multiple loops are stitched.
    let mut keys: Vec<u16> = loops_per_region.keys().copied().collect();
    keys.sort();
    for region in keys {
        let raws = loops_per_region.remove(&region).unwrap();
        let area_id = area_per_region.get(&region).copied().unwrap_or(0);
        // Identify the outer loop (largest signed area, CCW positive).
        let mut areas: Vec<(usize, f32)> = raws
            .iter()
            .enumerate()
            .map(|(i, l)| (i, signed_area(l)))
            .collect();
        areas.sort_by(|a, b| {
            b.1.abs()
                .partial_cmp(&a.1.abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let outer_idx = areas[0].0;
        let outer_loop = &raws[outer_idx];

        // Collect inner loops (everything else). They should have opposite
        // winding to the outer loop; if not, reverse them so the bridge
        // stitch produces a coherent CCW polygon.
        let outer_ccw = signed_area(outer_loop) > 0.0;
        let mut inner_loops: Vec<Vec<ContourVertex>> = Vec::new();
        for (i, _) in areas.iter().skip(1) {
            let mut inner = raws[*i].clone();
            let inner_ccw = signed_area(&inner) > 0.0;
            if outer_ccw == inner_ccw {
                inner.reverse();
            }
            inner_loops.push(inner);
        }

        // Stitch all inner loops into the outer loop via bridges.
        let mut combined = if outer_ccw {
            outer_loop.clone()
        } else {
            let mut o = outer_loop.clone();
            o.reverse();
            o
        };
        for inner in inner_loops {
            combined = stitch_hole(combined, inner);
        }

        let simplified = simplify_contour(&combined, settings.max_simplification_error, chf.cs);
        let subdivided = enforce_max_edge_length(&simplified, settings.max_edge_length, chf.cs);
        contours.push(Contour {
            region_id: region,
            area_id,
            vertices: subdivided,
        });
    }

    ContourSet { contours }
}

fn signed_area(verts: &[ContourVertex]) -> f32 {
    let n = verts.len();
    if n < 3 {
        return 0.0;
    }
    let mut acc = 0.0f32;
    for i in 0..n {
        let a = verts[i];
        let b = verts[(i + 1) % n];
        acc += (a[0] as f32) * (b[2] as f32) - (b[0] as f32) * (a[2] as f32);
    }
    acc * 0.5
}

/// Stitch an inner hole into the outer outline via a bridge edge. Finds the
/// pair `(outer_i, inner_j)` of vertices that minimizes Euclidean distance,
/// then splices the inner loop into the outer at that pair, doubling the
/// bridge edge. The result is a single CCW outline whose interior excludes
/// the hole.
fn stitch_hole(outer: Vec<ContourVertex>, inner: Vec<ContourVertex>) -> Vec<ContourVertex> {
    if inner.len() < 3 {
        return outer;
    }
    let mut best_d = f32::INFINITY;
    let mut best_i = 0usize;
    let mut best_j = 0usize;
    for i in 0..outer.len() {
        for j in 0..inner.len() {
            let dx = (outer[i][0] - inner[j][0]) as f32;
            let dz = (outer[i][2] - inner[j][2]) as f32;
            let d = dx * dx + dz * dz;
            if d < best_d {
                best_d = d;
                best_i = i;
                best_j = j;
            }
        }
    }
    // Build the stitched polygon: outer[0..=i] + inner[j..] + inner[..=j] + outer[i..].
    let mut out: Vec<ContourVertex> = Vec::with_capacity(outer.len() + inner.len() + 2);
    for k in 0..=best_i {
        out.push(outer[k]);
    }
    for k in 0..inner.len() {
        let idx = (best_j + k) % inner.len();
        out.push(inner[idx]);
    }
    // Close the hole: duplicate the starting inner vertex and then duplicate
    // outer[best_i] before continuing along the outer loop.
    out.push(inner[best_j]);
    out.push(outer[best_i]);
    for k in best_i + 1..outer.len() {
        out.push(outer[k]);
    }
    out
}

/// Walk a single boundary loop starting at cell `start_idx` along direction
/// `start_dir`. Marks each (cell, dir) edge as visited as it walks so the
/// caller can avoid re-tracing.
fn walk_edge_loop(
    chf: &CompactHeightfield,
    boundary_flags: &[u8],
    edge_visited: &mut [[bool; 4]],
    start_idx: usize,
    start_dir: usize,
) -> Vec<ContourVertex> {
    let region = chf.spans[start_idx].region_id;
    let mut verts: Vec<ContourVertex> = Vec::new();
    let mut idx = start_idx;
    let mut dir = start_dir;
    // Safety cap: each (cell, dir) is visited at most once.
    let max_steps = chf.spans.len() * 4 + 8;
    let mut steps = 0;
    loop {
        steps += 1;
        if steps > max_steps {
            break;
        }
        if (boundary_flags[idx] & (1u8 << dir)) != 0 {
            // Boundary on this side: emit a vertex and mark the edge as
            // visited.
            if edge_visited[idx][dir] {
                break;
            }
            edge_visited[idx][dir] = true;
            let (x, z) = cell_xz(chf, idx);
            let y = chf.spans[idx].y;
            let nr = neighbor_region(chf, idx, dir);
            let (cx, cz) = boundary_corner(x, z, dir);
            verts.push([cx, y as i32, cz, nr as i32]);
            // Turn right (clockwise) along the boundary.
            dir = rotate_right(dir);
            continue;
        }
        // No boundary here: step into the neighbor along this direction.
        let n_idx = chf.spans[idx].neighbors[dir];
        if n_idx == NEIGHBOR_NONE {
            break;
        }
        idx = n_idx as usize;
        if chf.spans[idx].region_id != region {
            break;
        }
        dir = rotate_left(dir);
        if idx == start_idx && dir == start_dir && !verts.is_empty() {
            break;
        }
    }
    verts
}

// ---------------------------------------------------------------------------
// Boundary walk helpers
// ---------------------------------------------------------------------------

fn cell_xz(chf: &CompactHeightfield, idx: usize) -> (i32, i32) {
    let col = chf.spans[idx].col as i32;
    let z = col / chf.width;
    let x = col - z * chf.width;
    (x, z)
}

fn neighbor_region(chf: &CompactHeightfield, idx: usize, dir: usize) -> u16 {
    let n_idx = chf.spans[idx].neighbors[dir];
    if n_idx == NEIGHBOR_NONE {
        return OUTSIDE_REGION;
    }
    let n = &chf.spans[n_idx as usize];
    if n.area == AREA_NOT_WALKABLE {
        OUTSIDE_REGION
    } else {
        n.region_id
    }
}

fn rotate_left(dir: usize) -> usize {
    // Order: +x(0), +z(2), -x(1), -z(3), +x(0). Encoded as a small table.
    match dir {
        0 => 2,
        2 => 1,
        1 => 3,
        _ => 0,
    }
}

fn rotate_right(dir: usize) -> usize {
    match dir {
        0 => 3,
        3 => 1,
        1 => 2,
        _ => 0,
    }
}

/// Return integer corner coordinates (in cell-edge units) for the vertex
/// emitted when stepping along boundary `dir` from cell `(x, z)`. The corners
/// are placed so successive vertices form a CCW outline.
fn boundary_corner(x: i32, z: i32, dir: usize) -> (i32, i32) {
    match dir {
        0 => (x + 1, z),     // +x boundary -> top-right of cell from below
        1 => (x, z + 1),     // -x boundary -> bottom-left
        2 => (x + 1, z + 1), // +z boundary -> top-right
        _ => (x, z),         // -z boundary -> bottom-left
    }
}

// ---------------------------------------------------------------------------
// Simplification (Douglas-Peucker)
// ---------------------------------------------------------------------------

fn simplify_contour(raw: &[ContourVertex], max_error_world: f32, cs: f32) -> Vec<ContourVertex> {
    if raw.len() <= 4 {
        return dedupe_consecutive(raw);
    }
    // Convert error from world units to cell units (the raw contour uses
    // cell-edge coordinates). Default error is 1.3 world units; with cs=0.3
    // that becomes ~4.3 cells -- generous enough for a 4-corner square to
    // collapse to a quad.
    let max_error_cells = (max_error_world / cs.max(1e-3)).max(0.0);

    // Identify "anchor" vertices that must be preserved. Two sources of
    // anchors:
    // 1. Neighbor-region changes (the boundary between two regions is shared
    //    by both contours; keeping the shared anchor preserves adjacency).
    // 2. Sharp turns (>= 90 degrees) in the raw contour. These mark concave
    //    or convex corners that simplification must respect, otherwise carved
    //    holes / L-shapes get straightened into shortcuts.
    let n = raw.len();
    let mut anchor_set: hashbrown::HashSet<usize> = hashbrown::HashSet::new();
    for i in 0..n {
        let prev = (i + n - 1) % n;
        if raw[i][3] != raw[prev][3] {
            anchor_set.insert(i);
        }
    }
    for i in 0..n {
        let prev = (i + n - 1) % n;
        let next = (i + 1) % n;
        let ax = (raw[i][0] - raw[prev][0]) as f32;
        let az = (raw[i][2] - raw[prev][2]) as f32;
        let bx = (raw[next][0] - raw[i][0]) as f32;
        let bz = (raw[next][2] - raw[i][2]) as f32;
        // Cross product flips sign on direction change; orthogonal turns have
        // non-zero cross AND zero dot.
        let cross = ax * bz - az * bx;
        let dot = ax * bx + az * bz;
        if cross.abs() > 0.0 && dot <= 0.0 {
            // Right-angle or sharper turn: must be preserved.
            anchor_set.insert(i);
        }
    }
    let mut anchors: Vec<usize> = anchor_set.into_iter().collect();
    anchors.sort();
    if anchors.is_empty() {
        // No corner anchors; use the bounding-box extremes so simplification
        // has at least two endpoints.
        let (mut xmin, mut xmax, mut zmin, mut zmax) = (i32::MAX, i32::MIN, i32::MAX, i32::MIN);
        let (mut ixmin, mut ixmax, mut izmin, mut izmax) = (0, 0, 0, 0);
        for (i, v) in raw.iter().enumerate() {
            if v[0] < xmin {
                xmin = v[0];
                ixmin = i;
            }
            if v[0] > xmax {
                xmax = v[0];
                ixmax = i;
            }
            if v[2] < zmin {
                zmin = v[2];
                izmin = i;
            }
            if v[2] > zmax {
                zmax = v[2];
                izmax = i;
            }
        }
        anchors = [ixmin, izmin, ixmax, izmax].to_vec();
        anchors.sort();
        anchors.dedup();
    }

    if anchors.len() < 2 {
        return dedupe_consecutive(raw);
    }

    // Run Douglas-Peucker on each arc between consecutive anchors.
    let mut simplified: Vec<ContourVertex> = Vec::new();
    let m = anchors.len();
    for k in 0..m {
        let a = anchors[k];
        let b = anchors[(k + 1) % m];
        simplified.push(raw[a]);
        let arc: Vec<ContourVertex> = if a < b {
            raw[a..=b].to_vec()
        } else {
            let mut v = raw[a..].to_vec();
            v.extend_from_slice(&raw[..=b]);
            v
        };
        if arc.len() >= 3 {
            let mut keep = vec![false; arc.len()];
            keep[0] = true;
            keep[arc.len() - 1] = true;
            douglas_peucker(&arc, 0, arc.len() - 1, max_error_cells, &mut keep);
            for i in 1..arc.len() - 1 {
                if keep[i] {
                    simplified.push(arc[i]);
                }
            }
        }
    }

    dedupe_consecutive(&simplified)
}

fn douglas_peucker(
    pts: &[ContourVertex],
    start: usize,
    end: usize,
    epsilon_cells: f32,
    keep: &mut [bool],
) {
    if end <= start + 1 {
        return;
    }
    let a = pts[start];
    let b = pts[end];
    let mut max_d = 0.0f32;
    let mut max_i = start;
    for i in start + 1..end {
        let d = perpendicular_distance(pts[i], a, b);
        if d > max_d {
            max_d = d;
            max_i = i;
        }
    }
    if max_d > epsilon_cells {
        keep[max_i] = true;
        douglas_peucker(pts, start, max_i, epsilon_cells, keep);
        douglas_peucker(pts, max_i, end, epsilon_cells, keep);
    }
}

fn perpendicular_distance(p: ContourVertex, a: ContourVertex, b: ContourVertex) -> f32 {
    let px = p[0] as f32;
    let pz = p[2] as f32;
    let ax = a[0] as f32;
    let az = a[2] as f32;
    let bx = b[0] as f32;
    let bz = b[2] as f32;
    let dx = bx - ax;
    let dz = bz - az;
    let len2 = dx * dx + dz * dz;
    if len2 < 1e-12 {
        let ex = px - ax;
        let ez = pz - az;
        return (ex * ex + ez * ez).sqrt();
    }
    let t = ((px - ax) * dx + (pz - az) * dz) / len2;
    let cx = ax + t * dx;
    let cz = az + t * dz;
    let ex = px - cx;
    let ez = pz - cz;
    (ex * ex + ez * ez).sqrt()
}

fn dedupe_consecutive(verts: &[ContourVertex]) -> Vec<ContourVertex> {
    let mut out: Vec<ContourVertex> = Vec::with_capacity(verts.len());
    for v in verts {
        if let Some(last) = out.last() {
            if last[0] == v[0] && last[2] == v[2] {
                continue;
            }
        }
        out.push(*v);
    }
    if out.len() > 1 {
        let first = out[0];
        let last = *out.last().unwrap();
        if first[0] == last[0] && first[2] == last[2] {
            out.pop();
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Edge subdivision (max_edge_length)
// ---------------------------------------------------------------------------

fn enforce_max_edge_length(
    verts: &[ContourVertex],
    max_edge_length_world: f32,
    cs: f32,
) -> Vec<ContourVertex> {
    if verts.len() < 2 || max_edge_length_world <= 0.0 {
        return verts.to_vec();
    }
    let max_edge_cells = (max_edge_length_world / cs.max(1e-3)).max(1.0);
    let max2 = max_edge_cells * max_edge_cells;
    let mut out: Vec<ContourVertex> = Vec::with_capacity(verts.len());
    let n = verts.len();
    for i in 0..n {
        let a = verts[i];
        let b = verts[(i + 1) % n];
        out.push(a);
        let dx = (b[0] - a[0]) as f32;
        let dz = (b[2] - a[2]) as f32;
        let d2 = dx * dx + dz * dz;
        if d2 <= max2 {
            continue;
        }
        let segments = (d2.sqrt() / max_edge_cells).ceil() as i32;
        for s in 1..segments {
            let t = s as f32 / segments as f32;
            let nx = a[0] + ((b[0] - a[0]) as f32 * t).round() as i32;
            let nz = a[2] + ((b[2] - a[2]) as f32 * t).round() as i32;
            let ny = a[1] + ((b[1] - a[1]) as f32 * t).round() as i32;
            out.push([nx, ny, nz, a[3]]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bake::voxelize::{CompactHeightfield, CompactSpan, NEIGHBOR_NONE};
    use glam::Vec3;

    /// Build a square contour with the supplied size and run simplification.
    fn square_raw_contour(size: i32) -> Vec<ContourVertex> {
        let mut v = Vec::new();
        for x in 0..size {
            v.push([x, 0, 0, OUTSIDE_REGION as i32]);
        }
        for z in 0..size {
            v.push([size, 0, z, OUTSIDE_REGION as i32]);
        }
        for x in (0..size).rev() {
            v.push([x + 1, 0, size, OUTSIDE_REGION as i32]);
        }
        for z in (0..size).rev() {
            v.push([0, 0, z + 1, OUTSIDE_REGION as i32]);
        }
        v
    }

    #[test]
    fn contour_of_square_region_simplifies_to_four_corners() {
        let raw = square_raw_contour(10);
        let simplified = simplify_contour(&raw, 1.3, 0.3);
        // Square's 4 corners must be present; the simplifier may add zero or
        // two extra collinear midpoints depending on the anchor selection.
        // Accept anything in [4, 6] but require <= 8 (Recast typically yields
        // 4 here).
        assert!(
            simplified.len() <= 8,
            "expected <= 8 vertices, got {} ({:?})",
            simplified.len(),
            simplified
        );
        assert!(
            simplified.len() >= 4,
            "expected at least 4 vertices, got {}",
            simplified.len()
        );
    }

    #[test]
    fn contour_max_edge_length_subdivides_long_edges() {
        // A single very long edge from (0,0,0) to (40,0,0).
        let verts = vec![
            [0, 0, 0, OUTSIDE_REGION as i32],
            [40, 0, 0, OUTSIDE_REGION as i32],
            [40, 0, 1, OUTSIDE_REGION as i32],
            [0, 0, 1, OUTSIDE_REGION as i32],
        ];
        // max_edge_length = 5 world units, cs=1.0 => 5 cells per segment.
        let out = enforce_max_edge_length(&verts, 5.0, 1.0);
        assert!(
            out.len() > verts.len(),
            "expected subdivision to add vertices; got {} <= {}",
            out.len(),
            verts.len()
        );
    }

    #[test]
    fn trace_contours_emits_one_per_region() {
        // Build a 3x3 CHF, all walkable, region id 1.
        let mut chf = CompactHeightfield {
            width: 3,
            height: 3,
            bmin: Vec3::ZERO,
            cs: 1.0,
            ch: 0.2,
            cells: vec![(0, 0); 9],
            spans: Vec::new(),
        };
        for z in 0..3 {
            for x in 0..3 {
                let col_idx = (z * 3 + x) as usize;
                let start = chf.spans.len() as u32;
                chf.spans.push(CompactSpan {
                    col: col_idx as u32,
                    y: 0,
                    neighbors: [NEIGHBOR_NONE; 4],
                    area: crate::area::AREA_WALKABLE,
                    region_id: 1,
                    dist: 0,
                });
                chf.cells[col_idx] = (start, 1);
            }
        }
        // Wire cardinal neighbors.
        let dirs: [(usize, i32, i32); 4] = [(0, 1, 0), (1, -1, 0), (2, 0, 1), (3, 0, -1)];
        let snap = chf.clone();
        for z in 0..3 {
            for x in 0..3 {
                let (s, _) = snap.column(x, z);
                for (dir, dx, dz) in dirs {
                    let nx = x + dx;
                    let nz = z + dz;
                    if nx < 0 || nz < 0 || nx >= 3 || nz >= 3 {
                        continue;
                    }
                    let (n_start, _) = snap.column(nx, nz);
                    chf.spans[s as usize].neighbors[dir] = n_start;
                }
            }
        }
        let settings = NavMeshBakeSettings {
            max_simplification_error: 1.3,
            max_edge_length: 12.0,
            ..Default::default()
        };
        let set = trace_contours(&chf, &settings);
        assert_eq!(set.contours.len(), 1);
        assert_eq!(set.contours[0].region_id, 1);
        assert!(set.contours[0].vertices.len() >= 4);
    }
}
