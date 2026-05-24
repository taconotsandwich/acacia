//! Stage 4 of the Recast pipeline: triangulate each contour into a polygon
//! mesh, merge adjacent triangles into larger convex polygons, deduplicate
//! shared vertices across contours, and build polygon adjacency.
//!
//! Algorithm:
//!
//! 1. Project each contour into the XZ plane and triangulate via ear clipping.
//!    This yields a triangle fan inside the contour with no T-junctions.
//! 2. Merge adjacent triangles when their union is still convex AND the
//!    resulting polygon has at most `max_verts_per_poly` vertices. Merging
//!    follows the Recast heuristic: at each step, find the pair of
//!    neighboring polygons whose shared edge is longest -- merging those
//!    produces the most "regular" output. Iterate until no further merge is
//!    legal.
//! 3. Build a global vertex array: contour vertices are quantized to the
//!    bake cell grid, so identical XZ positions across contours share an
//!    index. Y values can differ slightly between regions; we accept the
//!    first Y assigned to each (x, z) -- detail mesh accounts for height
//!    later.
//! 4. Build per-edge adjacency: for every polygon edge, record the matching
//!    edge on its neighbor polygon. Border edges keep [`NavMeshPolygon::SENTINEL`].

#![allow(clippy::too_many_arguments)]

use glam::Vec3;
use hashbrown::HashMap;

use super::contour::ContourSet;
use super::voxelize::CompactHeightfield;
use super::NavMeshBakeSettings;
use crate::area::AREA_WALKABLE;
use crate::navmesh::NavMeshPolygon;

/// Output of [`build_polygon_mesh`]. The vertex array is global (shared across
/// polygons); each polygon stores indices into it.
#[derive(Clone, Debug, Default)]
pub(crate) struct PolygonMesh {
    /// Global vertex list (deduplicated).
    pub vertices: Vec<Vec3>,
    /// Polygons with full adjacency.
    pub polygons: Vec<NavMeshPolygon>,
    /// Per-polygon area ids (parallel to `polygons`).
    pub area_ids: Vec<u8>,
}

/// Triangulate contours and merge into convex polygons. The compact
/// heightfield is supplied so we can convert integer contour coordinates back
/// to world space (`bmin + x*cs`, `bmin + y*ch`, `bmin + z*cs`).
pub(crate) fn build_polygon_mesh(
    contours: &ContourSet,
    chf: &CompactHeightfield,
    settings: &NavMeshBakeSettings,
) -> PolygonMesh {
    let max_verts = settings.max_verts_per_poly.clamp(3, 6) as usize;

    // ---------- Global vertex deduplication ----------
    //
    // Contour vertices use integer cell-edge coordinates; identical (x, z)
    // tuples across contours map to the same world position. We keep the
    // first Y seen for a given (x, z) to break ties deterministically.
    let mut vertex_map: HashMap<(i32, i32), u32> = HashMap::new();
    let mut vertices: Vec<Vec3> = Vec::new();
    let mut y_map: HashMap<(i32, i32), i32> = HashMap::new();

    let intern = |xz: (i32, i32),
                  y: i32,
                  vmap: &mut HashMap<(i32, i32), u32>,
                  ymap: &mut HashMap<(i32, i32), i32>,
                  vs: &mut Vec<Vec3>|
     -> u32 {
        if let Some(&idx) = vmap.get(&xz) {
            return idx;
        }
        let idx = vs.len() as u32;
        let wx = chf.bmin.x + xz.0 as f32 * chf.cs;
        let wz = chf.bmin.z + xz.1 as f32 * chf.cs;
        let wy = chf.bmin.y + y as f32 * chf.ch;
        vs.push(Vec3::new(wx, wy, wz));
        vmap.insert(xz, idx);
        ymap.insert(xz, y);
        idx
    };

    // ---------- Per-contour triangulation + merge ----------
    let mut polygons: Vec<NavMeshPolygon> = Vec::new();
    let mut area_ids: Vec<u8> = Vec::new();

    for contour in &contours.contours {
        if contour.vertices.len() < 3 {
            continue;
        }

        // Map contour vertices to global indices.
        let mut local_to_global: Vec<u32> = Vec::with_capacity(contour.vertices.len());
        for v in &contour.vertices {
            let g = intern(
                (v[0], v[2]),
                v[1],
                &mut vertex_map,
                &mut y_map,
                &mut vertices,
            );
            local_to_global.push(g);
        }
        // Drop consecutive duplicates introduced by the dedup above.
        let mut compact_local: Vec<u32> = Vec::with_capacity(local_to_global.len());
        for &i in &local_to_global {
            if let Some(&last) = compact_local.last() {
                if last == i {
                    continue;
                }
            }
            compact_local.push(i);
        }
        if compact_local.len() >= 2
            && *compact_local.first().unwrap() == *compact_local.last().unwrap()
        {
            compact_local.pop();
        }
        if compact_local.len() < 3 {
            continue;
        }

        // Triangulate via ear clipping in the XZ plane.
        let triangles = ear_clip(&compact_local, &vertices);
        if triangles.is_empty() {
            continue;
        }

        // Pack triangles into NavMeshPolygons.
        let mut tri_polys: Vec<Vec<u32>> = triangles
            .into_iter()
            .map(|tri| vec![tri[0], tri[1], tri[2]])
            .collect();

        // Merge until no further merge is legal.
        merge_polygons(&mut tri_polys, &vertices, max_verts);

        // Emit final polygons (with neighbors filled in later).
        for poly_verts in tri_polys {
            let mut pol = NavMeshPolygon::default();
            for (slot, &v) in poly_verts.iter().enumerate() {
                if slot < 6 {
                    pol.vertex_indices[slot] = v;
                }
            }
            pol.vertex_count = poly_verts.len().min(6) as u8;
            pol.area = contour.area_id;
            polygons.push(pol);
            area_ids.push(contour.area_id);
        }
    }

    // ---------- Adjacency ----------
    build_adjacency(&mut polygons);

    // Make sure every polygon's area is at least AREA_WALKABLE (the contour
    // tracer copies AREA_WALKABLE from spans, but if all upstream regions had
    // area 0 we accept it as-is).
    for poly in polygons.iter_mut() {
        if poly.area == crate::area::AREA_NOT_WALKABLE {
            poly.area = AREA_WALKABLE;
        }
    }

    PolygonMesh {
        vertices,
        polygons,
        area_ids,
    }
}

// ---------------------------------------------------------------------------
// Ear-clipping triangulation
// ---------------------------------------------------------------------------

fn ear_clip(loop_indices: &[u32], verts: &[Vec3]) -> Vec<[u32; 3]> {
    if loop_indices.len() < 3 {
        return Vec::new();
    }
    let mut indices: Vec<u32> = loop_indices.to_vec();
    let mut tris: Vec<[u32; 3]> = Vec::with_capacity(loop_indices.len().saturating_sub(2));

    // Compute the signed area in XZ to determine winding; if CW, reverse.
    let area = signed_area_xz(&indices, verts);
    if area < 0.0 {
        indices.reverse();
    }

    let mut guard = 0usize;
    while indices.len() > 3 {
        let n = indices.len();
        let mut found = false;
        for i in 0..n {
            let a = indices[(i + n - 1) % n];
            let b = indices[i];
            let c = indices[(i + 1) % n];
            if !is_convex_xz(verts[a as usize], verts[b as usize], verts[c as usize]) {
                continue;
            }
            // Reject ears that contain any other vertex.
            let mut ear_ok = true;
            for j in 0..n {
                if j == (i + n - 1) % n || j == i || j == (i + 1) % n {
                    continue;
                }
                let p = verts[indices[j] as usize];
                if point_in_triangle_xz(verts[a as usize], verts[b as usize], verts[c as usize], p)
                {
                    ear_ok = false;
                    break;
                }
            }
            if ear_ok {
                tris.push([a, b, c]);
                indices.remove(i);
                found = true;
                break;
            }
        }
        if !found {
            // Degenerate polygon; bail rather than loop forever.
            break;
        }
        guard += 1;
        if guard > loop_indices.len() * loop_indices.len() {
            break;
        }
    }
    if indices.len() == 3 {
        tris.push([indices[0], indices[1], indices[2]]);
    }
    tris
}

fn signed_area_xz(indices: &[u32], verts: &[Vec3]) -> f32 {
    let mut acc = 0.0f32;
    let n = indices.len();
    for i in 0..n {
        let a = verts[indices[i] as usize];
        let b = verts[indices[(i + 1) % n] as usize];
        acc += a.x * b.z - b.x * a.z;
    }
    acc * 0.5
}

fn is_convex_xz(a: Vec3, b: Vec3, c: Vec3) -> bool {
    let abx = b.x - a.x;
    let abz = b.z - a.z;
    let bcx = c.x - b.x;
    let bcz = c.z - b.z;
    // CCW cross > 0
    abx * bcz - abz * bcx > 1e-6
}

fn point_in_triangle_xz(a: Vec3, b: Vec3, c: Vec3, p: Vec3) -> bool {
    fn sign(p1: Vec3, p2: Vec3, p3: Vec3) -> f32 {
        (p1.x - p3.x) * (p2.z - p3.z) - (p2.x - p3.x) * (p1.z - p3.z)
    }
    let d1 = sign(p, a, b);
    let d2 = sign(p, b, c);
    let d3 = sign(p, c, a);
    let has_neg = (d1 < -1e-6) || (d2 < -1e-6) || (d3 < -1e-6);
    let has_pos = (d1 > 1e-6) || (d2 > 1e-6) || (d3 > 1e-6);
    !(has_neg && has_pos)
}

// ---------------------------------------------------------------------------
// Polygon merging
// ---------------------------------------------------------------------------

fn merge_polygons(polys: &mut Vec<Vec<u32>>, verts: &[Vec3], max_verts: usize) {
    loop {
        let mut best: Option<(usize, usize, usize, usize, f32)> = None; // (a, b, edge_a, edge_b, score)
        for i in 0..polys.len() {
            for j in i + 1..polys.len() {
                if polys[i].len() + polys[j].len() - 2 > max_verts {
                    continue;
                }
                let shared = find_shared_edge(&polys[i], &polys[j]);
                if let Some((ea, eb)) = shared {
                    // Test convexity of the merged polygon.
                    let merged = splice_polygons(&polys[i], &polys[j], ea, eb);
                    if merged.is_empty() {
                        continue;
                    }
                    if !polygon_is_convex_xz(&merged, verts) {
                        continue;
                    }
                    // Score: prefer merging long shared edges first (Mononen's
                    // heuristic).
                    let a0 = verts[polys[i][ea] as usize];
                    let a1 = verts[polys[i][(ea + 1) % polys[i].len()] as usize];
                    let len2 = (a1.x - a0.x).powi(2) + (a1.z - a0.z).powi(2);
                    if best.map(|(_, _, _, _, s)| s).unwrap_or(0.0) < len2 {
                        best = Some((i, j, ea, eb, len2));
                    }
                }
            }
        }
        match best {
            Some((i, j, ea, eb, _)) => {
                let merged = splice_polygons(&polys[i], &polys[j], ea, eb);
                // Remove polys[j] first (higher index) to keep i valid.
                polys.remove(j);
                polys[i] = merged;
            }
            None => break,
        }
    }
}

/// Find the shared edge between two polygons. Returns `(edge_index_in_a,
/// edge_index_in_b)` where the shared edge in A goes from `a[ea]` to
/// `a[ea+1]` and in B from `b[eb+1]` to `b[eb]` (opposite winding because
/// CCW polygons that share an edge traverse it in opposite directions).
fn find_shared_edge(a: &[u32], b: &[u32]) -> Option<(usize, usize)> {
    for ea in 0..a.len() {
        let a0 = a[ea];
        let a1 = a[(ea + 1) % a.len()];
        for eb in 0..b.len() {
            let b0 = b[eb];
            let b1 = b[(eb + 1) % b.len()];
            if a0 == b1 && a1 == b0 {
                return Some((ea, eb));
            }
        }
    }
    None
}

/// Combine two polygons along a shared edge into a single polygon. Both
/// polygons are assumed CCW; the shared edge is removed and the remaining
/// boundary is concatenated.
fn splice_polygons(a: &[u32], b: &[u32], ea: usize, eb: usize) -> Vec<u32> {
    let na = a.len();
    let nb = b.len();
    let mut out: Vec<u32> = Vec::with_capacity(na + nb - 2);
    // Walk A starting after the shared edge: a[ea+1], a[ea+2], ..., a[ea].
    let mut i = (ea + 1) % na;
    out.push(a[i]);
    let mut count = 1;
    while count < na - 1 {
        i = (i + 1) % na;
        out.push(a[i]);
        count += 1;
    }
    // Now jump to B starting after its shared edge: b[eb+1], ..., b[eb].
    let mut j = (eb + 1) % nb;
    out.push(b[j]);
    let mut count_b = 1;
    while count_b < nb - 1 {
        j = (j + 1) % nb;
        out.push(b[j]);
        count_b += 1;
    }
    // Dedupe consecutive duplicates introduced at the splice points.
    let mut deduped: Vec<u32> = Vec::with_capacity(out.len());
    for v in out {
        if let Some(&last) = deduped.last() {
            if last == v {
                continue;
            }
        }
        deduped.push(v);
    }
    if deduped.len() > 1 && *deduped.first().unwrap() == *deduped.last().unwrap() {
        deduped.pop();
    }
    deduped
}

fn polygon_is_convex_xz(indices: &[u32], verts: &[Vec3]) -> bool {
    if indices.len() < 3 {
        return false;
    }
    let n = indices.len();
    let mut sign_sum = 0.0f32;
    for i in 0..n {
        let a = verts[indices[(i + n - 1) % n] as usize];
        let b = verts[indices[i] as usize];
        let c = verts[indices[(i + 1) % n] as usize];
        let cross = (b.x - a.x) * (c.z - b.z) - (b.z - a.z) * (c.x - b.x);
        if cross < -1e-5 {
            return false;
        }
        sign_sum += cross;
    }
    sign_sum > 0.0
}

// ---------------------------------------------------------------------------
// Adjacency
// ---------------------------------------------------------------------------

pub(crate) fn build_adjacency(polygons: &mut [NavMeshPolygon]) {
    // Map (low, high) vertex-index pair -> (poly_index, edge_index). When a
    // second polygon hits the same edge, wire both up as neighbors.
    let mut edge_map: HashMap<(u32, u32), (u32, u8)> = HashMap::new();
    for (pi, poly) in polygons.iter().enumerate() {
        let n = poly.vertex_count as usize;
        for e in 0..n {
            let v0 = poly.vertex_indices[e];
            let v1 = poly.vertex_indices[(e + 1) % n];
            let key = if v0 < v1 { (v0, v1) } else { (v1, v0) };
            if let Some(&(other_poly, other_edge)) = edge_map.get(&key) {
                // Wire both polygons. We need to update both, but we can't
                // mutably borrow `polygons` while iterating; defer with a
                // staging list.
                edge_map.insert(key, (pi as u32, e as u8));
                let _ = other_poly;
                let _ = other_edge;
            } else {
                edge_map.insert(key, (pi as u32, e as u8));
            }
        }
    }
    // Rebuild adjacency in a second pass so both sides of every edge see the
    // other polygon.
    let mut pair_map: HashMap<(u32, u32), Vec<(u32, u8)>> = HashMap::new();
    for (pi, poly) in polygons.iter().enumerate() {
        let n = poly.vertex_count as usize;
        for e in 0..n {
            let v0 = poly.vertex_indices[e];
            let v1 = poly.vertex_indices[(e + 1) % n];
            let key = if v0 < v1 { (v0, v1) } else { (v1, v0) };
            pair_map.entry(key).or_default().push((pi as u32, e as u8));
        }
    }
    for entries in pair_map.values() {
        if entries.len() < 2 {
            continue;
        }
        // For each pair of polygons sharing this edge, wire them up.
        for i in 0..entries.len() {
            for j in 0..entries.len() {
                if i == j {
                    continue;
                }
                let (poly_i, edge_i) = entries[i];
                let (poly_j, _edge_j) = entries[j];
                let poly = &mut polygons[poly_i as usize];
                if (edge_i as usize) < poly.neighbors.len() {
                    poly.neighbors[edge_i as usize] = poly_j;
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Retriangulation entry point for runtime obstacle carving
// ---------------------------------------------------------------------------

/// Retriangulate a polygon outline into convex polygons and append them to the
/// supplied `polygons` / `area_ids` slices, building adjacency for the new
/// polygons. Exposed to the runtime obstacle-carving branch which uses the
/// same merge logic when re-tessellating boundary regions.
#[allow(dead_code)] // consumed by the obstacle-carving branch
pub(crate) fn retriangulate_polygons(
    outline_indices: &[u32],
    vertices: &[Vec3],
    max_verts: usize,
    area_id: u8,
    polygons: &mut Vec<NavMeshPolygon>,
    area_ids: &mut Vec<u8>,
) {
    let triangles = ear_clip(outline_indices, vertices);
    let mut tri_polys: Vec<Vec<u32>> = triangles
        .into_iter()
        .map(|t| vec![t[0], t[1], t[2]])
        .collect();
    merge_polygons(&mut tri_polys, vertices, max_verts.clamp(3, 6));
    for poly_verts in tri_polys {
        let mut pol = NavMeshPolygon::default();
        for (slot, &v) in poly_verts.iter().enumerate() {
            if slot < 6 {
                pol.vertex_indices[slot] = v;
            }
        }
        pol.vertex_count = poly_verts.len().min(6) as u8;
        pol.area = area_id;
        polygons.push(pol);
        area_ids.push(area_id);
    }
    build_adjacency(polygons);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bake::contour::{Contour, ContourSet, OUTSIDE_REGION};
    use crate::bake::voxelize::CompactHeightfield;

    fn simple_chf() -> CompactHeightfield {
        CompactHeightfield {
            width: 4,
            height: 4,
            bmin: Vec3::ZERO,
            cs: 1.0,
            ch: 0.2,
            cells: vec![(0, 0); 16],
            spans: Vec::new(),
        }
    }

    fn square_contour(area_id: u8, region_id: u16) -> Contour {
        Contour {
            region_id,
            area_id,
            vertices: vec![
                [0, 0, 0, OUTSIDE_REGION as i32],
                [4, 0, 0, OUTSIDE_REGION as i32],
                [4, 0, 4, OUTSIDE_REGION as i32],
                [0, 0, 4, OUTSIDE_REGION as i32],
            ],
        }
    }

    #[test]
    fn triangulate_square_contour_into_one_polygon_after_merge() {
        let chf = simple_chf();
        let contours = ContourSet {
            contours: vec![square_contour(0, 1)],
        };
        let settings = NavMeshBakeSettings::default();
        let mesh = build_polygon_mesh(&contours, &chf, &settings);
        // Square should triangulate to two triangles that merge into a single
        // quad with 4 vertices.
        assert_eq!(
            mesh.polygons.len(),
            1,
            "expected 1 polygon, got {}",
            mesh.polygons.len()
        );
        assert_eq!(mesh.polygons[0].vertex_count, 4);
        // Vertex array should contain the 4 square corners.
        assert_eq!(mesh.vertices.len(), 4);
    }

    #[test]
    fn polygon_adjacency_is_symmetric() {
        // Two adjacent 4x4 squares: A = (0..4)x(0..4), B = (4..8)x(0..4).
        // They share the edge x=4, z in [0..4].
        let chf = CompactHeightfield {
            width: 8,
            height: 4,
            bmin: Vec3::ZERO,
            cs: 1.0,
            ch: 0.2,
            cells: vec![(0, 0); 32],
            spans: Vec::new(),
        };
        let contours = ContourSet {
            contours: vec![
                Contour {
                    region_id: 1,
                    area_id: 0,
                    vertices: vec![
                        [0, 0, 0, OUTSIDE_REGION as i32],
                        [4, 0, 0, 2],
                        [4, 0, 4, 2],
                        [0, 0, 4, OUTSIDE_REGION as i32],
                    ],
                },
                Contour {
                    region_id: 2,
                    area_id: 0,
                    vertices: vec![
                        [4, 0, 0, 1],
                        [8, 0, 0, OUTSIDE_REGION as i32],
                        [8, 0, 4, OUTSIDE_REGION as i32],
                        [4, 0, 4, 1],
                    ],
                },
            ],
        };
        let settings = NavMeshBakeSettings::default();
        let mesh = build_polygon_mesh(&contours, &chf, &settings);
        // Two quads, each with 4 vertices and adjacent to the other.
        assert_eq!(mesh.polygons.len(), 2);
        // Find the shared edge in each polygon.
        let a = &mesh.polygons[0];
        let b = &mesh.polygons[1];
        let mut a_to_b = false;
        let mut b_to_a = false;
        for n in &a.neighbors {
            if *n == 1 {
                a_to_b = true;
            }
        }
        for n in &b.neighbors {
            if *n == 0 {
                b_to_a = true;
            }
        }
        assert!(
            a_to_b,
            "polygon 0 should list polygon 1 as a neighbor; got {:?}",
            a.neighbors
        );
        assert!(
            b_to_a,
            "polygon 1 should list polygon 0 as a neighbor; got {:?}",
            b.neighbors
        );
    }
}
