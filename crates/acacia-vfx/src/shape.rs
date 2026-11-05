//! Mesh-surface sampling data for `MeshSurface` emitter shapes.
//!
//! A `MeshSurface` shape spawns particles on a mesh, area-weighted. The
//! triangle list and its cumulative-area prefix sums are built once per mesh
//! ([`MeshSampleData`]), cached per mesh id ([`MeshSampleDataCache`]) and
//! uploaded once for the GPU spawn kernel ([`MeshTriangleGpu`]). Both
//! backends pick the triangle and the barycentric point from the same hashed
//! draws, so a particle lands on the same spot on either.

use std::collections::{HashMap, hash_map::Entry};

use acacia_core::{AssetId, Resource};
use acacia_loader::{AssetServer, HandleState};
use acacia_mesh::Mesh;
use bytemuck::{Pod, Zeroable};
use glam::Vec3;

use crate::random::ParticleRandom;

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

/// One triangle packed for the GPU spawn kernel's mesh-surface sampler.
///
/// Mirrors `MeshTriangle` in `shaders/vfx/particle_spawn.wgsl` byte-for-byte (96
/// bytes, six `vec4` lanes). Each `vec4` carries one `vec3` payload plus a scalar
/// tail; the `.w` of the first lane holds the running [`cumulative_area`] so the
/// kernel can binary-search a single storage buffer for the area-weighted
/// triangle. All three vertex positions AND all three vertex normals are stored
/// so the GPU reproduces the CPU's barycentric position + interpolated-normal
/// formula exactly (not just a face normal): authored per-vertex normals are
/// honored, and a mesh without normals stores the face normal triplicated (the
/// CPU `SampleTriangle::normals` convention), so the interpolation collapses to
/// the face normal as the CPU does.
///
/// `cumulative_area` is the inclusive prefix sum of triangle area up to and
/// including this triangle (identical to the CPU [`SampleTriangle::cumulative_area`]).
///
/// [`cumulative_area`]: MeshTriangleGpu::p0_area
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct MeshTriangleGpu {
    /// `xyz` = vertex 0 position; `w` = cumulative area through this triangle.
    pub p0_area: [f32; 4],
    /// `xyz` = vertex 1 position; `w` = padding.
    pub p1: [f32; 4],
    /// `xyz` = vertex 2 position; `w` = padding.
    pub p2: [f32; 4],
    /// `xyz` = vertex 0 normal; `w` = padding.
    pub n0: [f32; 4],
    /// `xyz` = vertex 1 normal; `w` = padding.
    pub n1: [f32; 4],
    /// `xyz` = vertex 2 normal; `w` = padding.
    pub n2: [f32; 4],
}

/// Stride of one [`MeshTriangleGpu`] in bytes (must match the WGSL struct).
pub const MESH_TRIANGLE_GPU_STRIDE: u64 = std::mem::size_of::<MeshTriangleGpu>() as u64;

const _: () = assert!(
    MESH_TRIANGLE_GPU_STRIDE == 96,
    "MeshTriangleGpu must be 96 bytes to match the WGSL MeshTriangle struct"
);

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

    /// Pack the triangle list into the GPU storage-buffer layout
    /// ([`MeshTriangleGpu`]): one record per triangle carrying its three vertex
    /// positions, three vertex normals, and the inclusive cumulative-area prefix
    /// sum. This is the single storage buffer the spawn pass binds for a
    /// mesh-surface emitter (keeping the pass within the 4-storage-buffer cap);
    /// upload it once per unique mesh and cache it.
    pub fn gpu_triangles(&self) -> Vec<MeshTriangleGpu> {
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
    pub(crate) fn sample_hashed(&self, random: ParticleRandom) -> (Vec3, Vec3) {
        // Area-weighted triangle selection via the cumulative-area prefix sum.
        let target = random.unit(0x91) * self.total_area;
        let idx = self
            .triangles
            .partition_point(|t| t.cumulative_area < target)
            .min(self.triangles.len() - 1);
        let tri = &self.triangles[idx];

        // Uniform barycentric coordinates over the triangle.
        let mut u = random.unit(0x92);
        let mut v = random.unit(0x93);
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
/// and the GPU prepare system (`render_gpu::resolve_mesh_sample_data` is a thin
/// wrapper over it), so both backends resolve the same mesh the same way and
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

/// Per-mesh cache of built [`MeshSampleData`], keyed by mesh [`AssetId`].
///
/// The CPU simulate system inserts this resource lazily and consults it before
/// rebuilding a mesh's sampling data: the triangle list + cumulative-area prefix
/// sums are computed once per unique mesh (via [`resolve_mesh_sample_data`] →
/// [`MeshSampleData::from_mesh`]) and reused every frame, mirroring how the GPU
/// path caches its uploaded packed-triangle buffer per mesh id in
/// [`GpuParticleState`](crate::gpu::GpuParticleState). A mesh that has not
/// resolved yet (still loading) is not cached, so the emitter keeps taking the
/// Point fallback until the mesh is `Loaded` — then the built data is cached and
/// the emitter spawns on the surface.
#[derive(Debug, Default)]
pub struct MeshSampleDataCache {
    entries: HashMap<AssetId, MeshSampleData>,
}

impl Resource for MeshSampleDataCache {}

impl MeshSampleDataCache {
    /// Create an empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Get the cached [`MeshSampleData`] for `mesh_id`, resolving + building it
    /// on a cache miss via [`resolve_mesh_sample_data`].
    ///
    /// Returns `None` (and caches nothing) while the mesh is unresolved / still
    /// loading, so the caller takes the Point fallback until it is `Loaded`.
    /// Once built, the data is cached and reused every frame.
    pub fn get_or_build(
        &mut self,
        server: &AssetServer,
        mesh_id: AssetId,
    ) -> Option<&MeshSampleData> {
        if let Entry::Vacant(entry) = self.entries.entry(mesh_id) {
            let data = resolve_mesh_sample_data(server, mesh_id)?;
            entry.insert(data);
        }
        self.entries.get(&mesh_id)
    }

    /// Number of distinct meshes with cached sampling data.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the cache holds no entries.
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether a mesh id already has cached sampling data.
    #[cfg(test)]
    pub fn contains(&self, mesh_id: AssetId) -> bool {
        self.entries.contains_key(&mesh_id)
    }
}

#[cfg(test)]
#[path = "tests/shape/mod.rs"]
mod tests;
