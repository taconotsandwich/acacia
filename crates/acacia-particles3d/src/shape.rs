//! Mesh-surface sampling data for `MeshSurface` emitter shapes.
//!
//! A `MeshSurface` shape spawns particles on a mesh, area-weighted. The
//! triangle list and its cumulative-area prefix sums are built once per mesh
//! ([`MeshSampleData`]), cached per mesh id ([`MeshSampleDataCache`](acacia_vfx::unstable::component_kit::MeshSampleDataCache)) and
//! uploaded once for the GPU spawn kernel ([`MeshTriangleGpu`]). Both
//! backends pick the triangle and the barycentric point from the same hashed
//! draws, so a particle lands on the same spot on either.

use acacia_core::AssetId;
use acacia_loader::{AssetServer, HandleState};
use acacia_mesh::Mesh;
use glam::Vec3;

#[cfg(test)]
use acacia_vfx::unstable::component_kit::MESH_TRIANGLE_GPU_STRIDE;
use acacia_vfx::unstable::component_kit::{MeshTriangleGpu, SurfaceSamples};

/// The axis an interpolated normal falls back to when it cancels out.
const UP_3D: Vec3 = Vec3::Y;

/// One triangle prepared for surface sampling.
#[derive(Debug, Clone, Copy)]
struct SampleTriangle {
    /// Triangle vertex positions.
    positions: [Vec3; 3],
    /// Per-vertex normals (face normal duplicated if the mesh lacks normals).
    normals: [Vec3; 3],
    /// Cumulative area up to and including this triangle (for weighted pick).
    cumulative_area: f32,
}

/// Precomputed mesh data for area-weighted surface sampling.
///
/// Build once per mesh with [`MeshSampleData::from_mesh`] and reuse across many
/// spawns. Holds the triangle list and a running total area so a single random
/// draw can select a triangle proportional to its area.
#[derive(Debug, Clone)]
pub struct MeshSampleData {
    triangles: Vec<SampleTriangle>,
    total_area: f32,
}

impl MeshSampleData {
    /// Precompute sampling data from a mesh.
    ///
    /// Returns `None` if the mesh yields no triangles with positive area
    /// (empty, degenerate, or fewer than three usable vertices). When indices
    /// are present they define triangles; otherwise vertices are taken three at
    /// a time. Zero-area triangles are skipped.
    pub fn from_mesh(mesh: &Mesh) -> Option<Self> {
        let positions = &mesh.positions;
        if positions.len() < 3 {
            return None;
        }
        let has_normals = mesh.normals.len() == positions.len();

        // Resolve an iterator of triangle index triples from either the index
        // buffer or sequential vertex order.
        let mut triangles = Vec::new();
        let mut cumulative_area = 0.0_f32;

        let mut push_tri = |i0: usize, i1: usize, i2: usize, out: &mut Vec<SampleTriangle>| {
            if i0 >= positions.len() || i1 >= positions.len() || i2 >= positions.len() {
                return;
            }
            let p0 = Vec3::from(positions[i0]);
            let p1 = Vec3::from(positions[i1]);
            let p2 = Vec3::from(positions[i2]);
            let cross = (p1 - p0).cross(p2 - p0);
            let area = 0.5 * cross.length();
            if area <= f32::EPSILON {
                return;
            }
            let face_normal = cross.normalize_or_zero();
            let normals = if has_normals {
                [
                    Vec3::from(mesh.normals[i0]),
                    Vec3::from(mesh.normals[i1]),
                    Vec3::from(mesh.normals[i2]),
                ]
            } else {
                [face_normal; 3]
            };
            cumulative_area += area;
            out.push(SampleTriangle {
                positions: [p0, p1, p2],
                normals,
                cumulative_area,
            });
        };

        if mesh.indices.len() >= 3 {
            for tri in mesh.indices.as_chunks::<3>().0 {
                push_tri(
                    tri[0] as usize,
                    tri[1] as usize,
                    tri[2] as usize,
                    &mut triangles,
                );
            }
        } else {
            let tri_count = positions.len() / 3;
            for t in 0..tri_count {
                push_tri(t * 3, t * 3 + 1, t * 3 + 2, &mut triangles);
            }
        }

        if triangles.is_empty() {
            return None;
        }
        let total_area = triangles.last().map(|t| t.cumulative_area).unwrap_or(0.0);
        if total_area <= f32::EPSILON {
            return None;
        }
        Some(Self {
            triangles,
            total_area,
        })
    }

    /// Number of usable (positive-area) triangles.
    #[cfg(test)]
    pub fn triangle_count(&self) -> usize {
        self.triangles.len()
    }

    /// Total surface area (== the last triangle's cumulative area). The GPU spawn
    /// kernel draws a uniform `u in [0, total_area)` and binary-searches the
    /// per-triangle cumulative areas, exactly like the CPU [`sample`](Self::sample).
    #[cfg(test)]
    pub fn total_area(&self) -> f32 {
        self.total_area
    }
}

impl SurfaceSamples for MeshSampleData {
    /// Pack the triangle list into the GPU storage-buffer layout
    /// ([`MeshTriangleGpu`]): one record per triangle carrying its three vertex
    /// positions, three vertex normals, and the inclusive cumulative-area prefix
    /// sum. This is the single storage buffer the spawn pass binds for a
    /// mesh-surface emitter (keeping the pass within the 4-storage-buffer cap);
    /// upload it once per unique mesh and cache it.
    fn gpu_triangles(&self) -> Vec<MeshTriangleGpu> {
        self.triangles
            .iter()
            .map(|t| MeshTriangleGpu {
                p0_area: [
                    t.positions[0].x,
                    t.positions[0].y,
                    t.positions[0].z,
                    t.cumulative_area,
                ],
                p1: [t.positions[1].x, t.positions[1].y, t.positions[1].z, 0.0],
                p2: [t.positions[2].x, t.positions[2].y, t.positions[2].z, 0.0],
                n0: [t.normals[0].x, t.normals[0].y, t.normals[0].z, 0.0],
                n1: [t.normals[1].x, t.normals[1].y, t.normals[1].z, 0.0],
                n2: [t.normals[2].x, t.normals[2].y, t.normals[2].z, 0.0],
            })
            .collect()
    }

    /// Sample a `(position, unit_normal)` pair on the mesh surface from a
    /// particle's hashed draws (salts `0x91..=0x93`, as the GPU kernel).
    fn sample(&self, draws: [f32; 3]) -> (Vec3, Vec3) {
        // Area-weighted triangle selection via the cumulative-area prefix sum.
        let target = draws[0] * self.total_area;
        let idx = self
            .triangles
            .partition_point(|t| t.cumulative_area < target)
            .min(self.triangles.len() - 1);
        let tri = &self.triangles[idx];

        // Uniform barycentric coordinates over the triangle.
        let mut u = draws[1];
        let mut v = draws[2];
        if u + v > 1.0 {
            u = 1.0 - u;
            v = 1.0 - v;
        }
        let w = 1.0 - u - v;
        let pos = tri.positions[0] * w + tri.positions[1] * u + tri.positions[2] * v;
        let normal =
            (tri.normals[0] * w + tri.normals[1] * u + tri.normals[2] * v).normalize_or_zero();
        // Fall back to a stable axis if interpolated normals cancel out.
        let normal = if normal == Vec3::ZERO { UP_3D } else { normal };
        (pos, normal)
    }
}

/// Resolve a `MeshSurface` emitter's mesh through the [`AssetServer`] and build
/// its [`MeshSampleData`].
///
/// Returns `None` when the mesh id is nil / unknown / still loading / yields no
/// usable triangles. Mirrors the effect-resolution helpers (prefer an existing
/// handle, else kick off a load that resolves on a later frame) so a
/// freshly-referenced mesh starts loading and the emitter samples the Point
/// fallback until it is ready (`MeshSurface`-without-data parity).
///
/// This is the single resolution chokepoint shared by the CPU simulate system
/// and the GPU prepare system through the registered mesh source, so both backends resolve the same mesh the same way and
/// take the identical Point fallback before it loads. It only *builds*
/// [`MeshSampleData`]; callers cache it (CPU via [`MeshSampleDataCache`], GPU via
/// its packed-buffer cache) so the triangle/area-CDF build is not repeated every
/// frame.
pub fn resolve_mesh_sample_data(server: &AssetServer, mesh_id: AssetId) -> Option<MeshSampleData> {
    if mesh_id == AssetId::NIL {
        return None;
    }
    let handle = server.get_handle::<Mesh>(mesh_id).or_else(|| {
        server
            .has_catalog_entry(mesh_id)
            .then(|| server.load::<Mesh>(mesh_id))
    })?;
    if handle.state() != HandleState::Loaded {
        return None;
    }
    let mesh = handle.get()?;
    MeshSampleData::from_mesh(&mesh)
}

#[cfg(test)]
#[path = "tests/shape/mod.rs"]
mod tests;
