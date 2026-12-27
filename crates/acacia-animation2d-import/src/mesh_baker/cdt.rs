//! Constrained Delaunay triangulation (earcut initial triangulation, interior
//! Steiner point insertion, and incremental Lawson edge-flip refinement).

use std::collections::{BTreeMap, BTreeSet};

use glam::Vec2;

use super::MeshBakeError;

pub(super) fn triangulate_island_cdt(
    contour: &[Vec2],
    interior: &[Vec2],
) -> Result<(Vec<Vec2>, Vec<[usize; 3]>), MeshBakeError> {
    let mut flat = Vec::with_capacity(contour.len() * 2);
    for p in contour {
        flat.push(f64::from(p.x));
        flat.push(f64::from(p.y));
    }
    let raw_indices = earcutr::earcut(&flat, &[], 2).map_err(|err| MeshBakeError::Triangulation {
        reason: err.to_string(),
    })?;
    if raw_indices.is_empty() || !raw_indices.len().is_multiple_of(3) {
        return Err(MeshBakeError::Triangulation {
            reason: "earcut returned no valid triangles".to_owned(),
        });
    }

    let mut points: Vec<Vec2> = Vec::with_capacity(contour.len() + interior.len());
    points.extend_from_slice(contour);
    let mut kept_interior: Vec<Vec2> = Vec::with_capacity(interior.len());
    let mut tris: Vec<[usize; 3]> = raw_indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[a, b, c]| ensure_ccw_tri(&points, [a, b, c]))
        .collect();

    for &pt in interior {
        let new_idx = points.len();
        if let Some(tri_idx) = find_containing_triangle(&points, &tris, pt) {
            points.push(pt);
            kept_interior.push(pt);
            let [a, b, c] = tris[tri_idx];
            tris[tri_idx] = ensure_ccw_tri(&points, [a, b, new_idx]);
            tris.push(ensure_ccw_tri(&points, [b, c, new_idx]));
            tris.push(ensure_ccw_tri(&points, [c, a, new_idx]));
        }
    }

    let mut constrained = BTreeSet::new();
    for i in 0..contour.len() {
        let a = i;
        let b = (i + 1) % contour.len();
        constrained.insert(canonical_edge(a, b));
    }
    lawson_delaunay_flip(&points, &mut tris, &constrained);
    Ok((kept_interior, tris))
}

fn canonical_edge(a: usize, b: usize) -> (usize, usize) {
    if a < b { (a, b) } else { (b, a) }
}

fn orient2d(a: Vec2, b: Vec2, c: Vec2) -> f64 {
    let ax = f64::from(a.x);
    let ay = f64::from(a.y);
    let bx = f64::from(b.x);
    let by = f64::from(b.y);
    let cx = f64::from(c.x);
    let cy = f64::from(c.y);
    (bx - ax) * (cy - ay) - (by - ay) * (cx - ax)
}

fn ensure_ccw_tri(points: &[Vec2], tri: [usize; 3]) -> [usize; 3] {
    if orient2d(points[tri[0]], points[tri[1]], points[tri[2]]) < 0.0 {
        [tri[0], tri[2], tri[1]]
    } else {
        tri
    }
}

fn find_containing_triangle(points: &[Vec2], tris: &[[usize; 3]], pt: Vec2) -> Option<usize> {
    for (idx, &[a, b, c]) in tris.iter().enumerate() {
        let o1 = orient2d(points[a], points[b], pt);
        let o2 = orient2d(points[b], points[c], pt);
        let o3 = orient2d(points[c], points[a], pt);
        if o1 >= -1e-6 && o2 >= -1e-6 && o3 >= -1e-6 {
            return Some(idx);
        }
    }
    None
}

fn in_circumcircle(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    let ax = f64::from(a.x) - f64::from(d.x);
    let ay = f64::from(a.y) - f64::from(d.y);
    let bx = f64::from(b.x) - f64::from(d.x);
    let by = f64::from(b.y) - f64::from(d.y);
    let cx = f64::from(c.x) - f64::from(d.x);
    let cy = f64::from(c.y) - f64::from(d.y);
    let a2 = ax * ax + ay * ay;
    let b2 = bx * bx + by * by;
    let c2 = cx * cx + cy * cy;
    let det = a2 * (bx * cy - by * cx) - b2 * (ax * cy - ay * cx) + c2 * (ax * by - ay * bx);
    det > 1e-6
}

#[derive(Clone, Copy, Default)]
struct EdgeOwners {
    first: Option<(usize, usize)>,
    second: Option<(usize, usize)>,
}

impl EdgeOwners {
    fn insert(&mut self, tri: usize, opp: usize) {
        if self.first.is_none() {
            self.first = Some((tri, opp));
        } else if self.second.is_none() && self.first != Some((tri, opp)) {
            self.second = Some((tri, opp));
        }
    }

    fn remove(&mut self, tri: usize) {
        if self.first.is_some_and(|(t, _)| t == tri) {
            self.first = self.second.take();
        } else if self.second.is_some_and(|(t, _)| t == tri) {
            self.second = None;
        }
    }
}

fn register_triangle_edges(edge_map: &mut BTreeMap<(usize, usize), EdgeOwners>, t_idx: usize, tri: [usize; 3]) {
    let [a, b, c] = tri;
    edge_map.entry(canonical_edge(a, b)).or_default().insert(t_idx, c);
    edge_map.entry(canonical_edge(b, c)).or_default().insert(t_idx, a);
    edge_map.entry(canonical_edge(c, a)).or_default().insert(t_idx, b);
}

fn unregister_triangle_edges(edge_map: &mut BTreeMap<(usize, usize), EdgeOwners>, t_idx: usize, tri: [usize; 3]) {
    let [a, b, c] = tri;
    for edge in [canonical_edge(a, b), canonical_edge(b, c), canonical_edge(c, a)] {
        if let Some(owners) = edge_map.get_mut(&edge) {
            owners.remove(t_idx);
            if owners.first.is_none() {
                edge_map.remove(&edge);
            }
        }
    }
}

fn lawson_delaunay_flip(points: &[Vec2], tris: &mut [[usize; 3]], constrained: &BTreeSet<(usize, usize)>) {
    let mut edge_map: BTreeMap<(usize, usize), EdgeOwners> = BTreeMap::new();
    for (t_idx, &tri) in tris.iter().enumerate() {
        register_triangle_edges(&mut edge_map, t_idx, tri);
    }

    let mut worklist: Vec<(usize, usize)> = edge_map
        .keys()
        .copied()
        .filter(|edge| !constrained.contains(edge))
        .collect();

    let max_flips = tris.len().saturating_mul(8).max(64);
    let mut flips = 0usize;
    while let Some(edge) = worklist.pop() {
        if flips >= max_flips || constrained.contains(&edge) {
            continue;
        }
        let Some(owners) = edge_map.get(&edge).copied() else {
            continue;
        };
        let (Some((t0, opp0)), Some((t1, opp1))) = (owners.first, owners.second) else {
            continue;
        };
        let (u, v) = edge;
        let (e0, e1) = if orient2d(points[u], points[v], points[opp0]) > 0.0 {
            (u, v)
        } else {
            (v, u)
        };
        if orient2d(points[opp0], points[opp1], points[e1]) <= 1e-6
            || orient2d(points[opp1], points[opp0], points[e0]) <= 1e-6
        {
            continue;
        }
        if in_circumcircle(points[e0], points[e1], points[opp0], points[opp1]) {
            let old0 = tris[t0];
            let old1 = tris[t1];
            unregister_triangle_edges(&mut edge_map, t0, old0);
            unregister_triangle_edges(&mut edge_map, t1, old1);
            let new0 = ensure_ccw_tri(points, [opp0, e0, opp1]);
            let new1 = ensure_ccw_tri(points, [opp0, opp1, e1]);
            tris[t0] = new0;
            tris[t1] = new1;
            register_triangle_edges(&mut edge_map, t0, new0);
            register_triangle_edges(&mut edge_map, t1, new1);
            flips += 1;
            for candidate in [
                canonical_edge(opp0, e0),
                canonical_edge(e0, opp1),
                canonical_edge(opp1, e1),
                canonical_edge(e1, opp0),
            ] {
                if !constrained.contains(&candidate) {
                    worklist.push(candidate);
                }
            }
        }
    }
}
