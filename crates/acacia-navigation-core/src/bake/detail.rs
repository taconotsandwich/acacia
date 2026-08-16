//! Stage 5 of the Recast pipeline: build a per-polygon detail mesh that
//! captures the heightfield's Y variation more accurately than the convex
//! polygon mesh. Detail vertices are sampled on a grid over each polygon's
//! XZ footprint and added when their height deviates from the polygon plane
//! by more than `detail_sample_max_error`.
//!
//! The detail mesh is consumed by `NavMeshQuery3D::sample_position` to give
//! accurate Y values; it is not used by A* (the pathfinder works on the
//! polygon mesh alone).
//!
//! Triangulation strategy: fan-from-centroid. Recast uses a constrained
//! Delaunay triangulation here, but for flat or near-flat polygons (the
//! common case in Acacia's first navmeshes) a centroid fan is correct and
//! considerably simpler. When a polygon has only its corner vertices (no
//! interior samples), the fan reduces to the same triangulation produced by
//! ear-clipping the polygon outline.

#![allow(clippy::too_many_arguments)]

use glam::Vec3;

use super::mesh::PolygonMesh;
use super::voxelize::Heightfield;
use super::NavMeshBakeSettings;
use crate::navmesh::NavMeshPolygon;

/// Output of [`build_detail_mesh`]. The `detail_triangles` array packs each
/// triangle as `[a, b, c, poly_flags]` where `a/b/c` are indices into
/// `detail_vertices`. The 4th byte stores per-polygon flags (currently 0).
#[derive(Clone, Debug, Default)]
pub(crate) struct DetailMesh {
    pub detail_vertices: Vec<Vec3>,
    pub detail_triangles: Vec<[u8; 4]>,
}

/// Build the detail mesh by sampling the heightfield per polygon.
pub(crate) fn build_detail_mesh(
    polymesh: &PolygonMesh,
    heightfield: &Heightfield,
    settings: &NavMeshBakeSettings,
) -> DetailMesh {
    let mut detail_vertices: Vec<Vec3> = Vec::new();
    let mut detail_triangles: Vec<[u8; 4]> = Vec::new();
    let sample_dist = settings.detail_sample_distance.max(0.1);
    let max_error = settings.detail_sample_max_error.max(0.0);

    for poly in &polymesh.polygons {
        let verts = polygon_vertices(poly, &polymesh.vertices);
        if verts.len() < 3 {
            continue;
        }
        // Sample heights on a grid covering the polygon's XZ footprint and
        // keep samples that deviate from the polygon plane by more than
        // `max_error`.
        let (pmin, pmax) = xz_bounds(&verts);
        let mut extra_samples: Vec<Vec3> = Vec::new();
        let mut x = pmin.x;
        while x <= pmax.x + 1e-3 {
            let mut z = pmin.z;
            while z <= pmax.z + 1e-3 {
                if point_in_polygon_xz(&verts, x, z) {
                    let plane_y = sample_polygon_plane_y(&verts, x, z);
                    let world_y = sample_heightfield_y(heightfield, x, z).unwrap_or(plane_y);
                    if (world_y - plane_y).abs() > max_error {
                        extra_samples.push(Vec3::new(x, world_y, z));
                    }
                }
                z += sample_dist;
            }
            x += sample_dist;
        }

        // Final vertex list for this polygon: corner verts + extra samples.
        let local_base = detail_vertices.len() as u32;
        let mut local: Vec<Vec3> = Vec::with_capacity(verts.len() + extra_samples.len());
        local.extend_from_slice(&verts);
        local.extend_from_slice(&extra_samples);
        detail_vertices.extend(local.iter().copied());

        // Triangulate via fan from centroid when interior samples exist;
        // otherwise fan from vertex 0 (matches an ear-clip on a convex
        // polygon).
        if extra_samples.is_empty() {
            // Fan from corner 0.
            for i in 1..verts.len() - 1 {
                let a = local_index(0);
                let b = local_index(i);
                let c = local_index(i + 1);
                detail_triangles.push([
                    safe_offset(local_base, a),
                    safe_offset(local_base, b),
                    safe_offset(local_base, c),
                    0,
                ]);
            }
        } else {
            // Fan from centroid.
            let centroid: Vec3 = {
                let mut acc = Vec3::ZERO;
                for v in &verts {
                    acc += *v;
                }
                acc / verts.len() as f32
            };
            // Append the centroid as the last vertex.
            let centroid_local = local.len();
            detail_vertices.push(centroid);
            let centroid_idx = local_index(centroid_local);
            // Triangle list: (centroid, corner_i, corner_(i+1)).
            for i in 0..verts.len() {
                let a = centroid_idx;
                let b = local_index(i);
                let c = local_index((i + 1) % verts.len());
                detail_triangles.push([
                    safe_offset(local_base, a),
                    safe_offset(local_base, b),
                    safe_offset(local_base, c),
                    0,
                ]);
            }
            // Then each extra sample becomes a fan from centroid through its
            // two nearest corner verts (rough approximation; sufficient for
            // height queries since the fan covers the polygon).
            for (k, _s) in extra_samples.iter().enumerate() {
                let sample_idx = local_index(verts.len() + k);
                let a = centroid_idx;
                let b = sample_idx;
                let c = local_index((k + 1) % extra_samples.len() + verts.len());
                detail_triangles.push([
                    safe_offset(local_base, a),
                    safe_offset(local_base, b),
                    safe_offset(local_base, c),
                    0,
                ]);
            }
        }
    }

    DetailMesh {
        detail_vertices,
        detail_triangles,
    }
}

fn safe_offset(base: u32, local: u8) -> u8 {
    // The on-wire format uses 8 bits per index; we clamp so we never overflow.
    // Detail vertex counts per polygon stay well under 256 for realistic
    // navmeshes (corner count + ~6x6 sample grid).
    let v = base.saturating_add(local as u32);
    if v > 255 {
        255
    } else {
        v as u8
    }
}

fn local_index(index: usize) -> u8 {
    index.min(u8::MAX as usize) as u8
}

fn polygon_vertices(poly: &NavMeshPolygon, verts: &[Vec3]) -> Vec<Vec3> {
    let n = poly.vertex_count.min(6) as usize;
    let mut out = Vec::with_capacity(n);
    for &vi in poly.vertex_indices.iter().take(n) {
        if vi == NavMeshPolygon::SENTINEL {
            continue;
        }
        if let Some(v) = verts.get(vi as usize) {
            out.push(*v);
        }
    }
    out
}

fn xz_bounds(verts: &[Vec3]) -> (Vec3, Vec3) {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for v in verts {
        min = min.min(*v);
        max = max.max(*v);
    }
    (min, max)
}

fn point_in_polygon_xz(verts: &[Vec3], x: f32, z: f32) -> bool {
    let mut inside = false;
    let n = verts.len();
    let mut j = n - 1;
    for i in 0..n {
        let zi = verts[i].z;
        let zj = verts[j].z;
        let xi = verts[i].x;
        let xj = verts[j].x;
        let intersects =
            ((zi > z) != (zj > z)) && (x < (xj - xi) * (z - zi) / (zj - zi + 1e-30) + xi);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn sample_polygon_plane_y(verts: &[Vec3], x: f32, z: f32) -> f32 {
    if verts.len() < 3 {
        return verts.first().map(|v| v.y).unwrap_or(0.0);
    }
    // Plane equation from first three verts.
    let a = verts[0];
    let b = verts[1];
    let c = verts[2];
    let n = (b - a).cross(c - a);
    if n.y.abs() < 1e-6 {
        // Vertical polygon: fall back to vertex 0's Y.
        return a.y;
    }
    a.y - (n.x * (x - a.x) + n.z * (z - a.z)) / n.y
}

fn sample_heightfield_y(hf: &Heightfield, x: f32, z: f32) -> Option<f32> {
    let cx = ((x - hf.bmin.x) / hf.cs).floor() as i32;
    let cz = ((z - hf.bmin.z) / hf.cs).floor() as i32;
    if cx < 0 || cz < 0 || cx >= hf.width || cz >= hf.height {
        return None;
    }
    let col_idx = (cz * hf.width + cx) as usize;
    let column = hf.spans.get(col_idx)?;
    // Return the top (smax) of the lowest walkable span as the floor height.
    for span in column {
        if span.walkable {
            return Some(hf.bmin.y + span.smax as f32 * hf.ch);
        }
    }
    column.first().map(|s| hf.bmin.y + s.smax as f32 * hf.ch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bake::mesh::PolygonMesh;
    use crate::bake::voxelize::{Heightfield, Span};

    fn flat_polygon() -> PolygonMesh {
        let verts = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(4.0, 0.0, 0.0),
            Vec3::new(4.0, 0.0, 4.0),
            Vec3::new(0.0, 0.0, 4.0),
        ];
        let mut poly = NavMeshPolygon::default();
        poly.vertex_indices[0] = 0;
        poly.vertex_indices[1] = 1;
        poly.vertex_indices[2] = 2;
        poly.vertex_indices[3] = 3;
        poly.vertex_count = 4;
        poly.area = 0;
        PolygonMesh {
            vertices: verts,
            polygons: vec![poly],
            area_ids: vec![0],
        }
    }

    fn flat_heightfield() -> Heightfield {
        let cs = 1.0;
        let ch = 0.2;
        let width = 4;
        let height = 4;
        let mut spans = vec![Vec::new(); (width * height) as usize];
        for col in spans.iter_mut() {
            col.push(Span {
                smin: 0,
                smax: 0,
                area: 0,
                walkable: true,
            });
        }
        Heightfield {
            width,
            height,
            bmin: Vec3::ZERO,
            bmax: Vec3::new(4.0, 1.0, 4.0),
            cs,
            ch,
            spans,
        }
    }

    #[test]
    fn detail_mesh_for_flat_polygon_has_no_extra_verts() {
        let polymesh = flat_polygon();
        let hf = flat_heightfield();
        let settings = NavMeshBakeSettings {
            detail_sample_distance: 1.0,
            detail_sample_max_error: 0.5,
            ..Default::default()
        };
        let detail = build_detail_mesh(&polymesh, &hf, &settings);
        // Detail vertex count should equal corner count when the heightfield
        // is flat enough to satisfy `detail_sample_max_error`.
        assert_eq!(
            detail.detail_vertices.len(),
            polymesh.vertices.len(),
            "expected {} corner verts, got {}",
            polymesh.vertices.len(),
            detail.detail_vertices.len()
        );
        // The detail triangle list should still cover the polygon.
        assert!(!detail.detail_triangles.is_empty());
    }
}
