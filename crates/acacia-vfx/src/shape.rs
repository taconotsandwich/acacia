//! Emitter shapes: where new particles spawn and which way they head.
//!
//! Each shape produces an *initial position* (local to the emitter transform)
//! and a *unit direction* used, scaled by the emitter's speed range, as the
//! initial velocity. The 3D and 2D shape sets are separate concrete enums (not
//! generic over the particle vector type) because their sampling math differs.
//!
//! The convention for the "up" / outward axis on directional 3D shapes
//! (`Hemisphere`, `Cone`) is `+Y`.
//!
//! All sampling is driven by the deterministic [`Rng`], so a given emitter
//! seed replays identically. Returned directions are unit length, except in
//! documented degenerate cases where they fall back to a random unit-sphere
//! direction (never `NaN`).

use std::collections::HashMap;

use acacia_core::{AssetId, Resource};
use acacia_loader::{AssetServer, Handle, HandleState};
use acacia_mesh::Mesh;
use bytemuck::{Pod, Zeroable};
use glam::{Vec2, Vec3};

use crate::rng::Rng;

/// The outward / up axis used by directional 3D shapes.
const UP_3D: Vec3 = Vec3::Y;

/// 3D emitter shapes.
///
/// `PartialEq` is implemented by hand because [`Handle<Mesh>`] is not itself
/// `PartialEq`; two `MeshSurface` variants compare equal when their handles
/// refer to the same asset id.
#[derive(Debug, Clone)]
pub enum EmitterShape3D {
    /// A single point at the origin.
    Point,
    /// Solid sphere of the given radius (volume-uniform spawn).
    Sphere {
        /// Sphere radius.
        radius: f32,
    },
    /// Upper half (`+Y`) of a solid sphere.
    Hemisphere {
        /// Sphere radius.
        radius: f32,
    },
    /// A cone opening along `+Y`.
    Cone {
        /// Half-angle of the cone in radians.
        angle: f32,
        /// Radius of the cone base disk at the origin.
        radius: f32,
        /// Length of the cone along its axis (reserved for future volumetric
        /// spawning; position is sampled on the base disk).
        length: f32,
    },
    /// Axis-aligned box centered at the origin.
    Box {
        /// Half the box extents along each axis.
        half_extents: Vec3,
    },
    /// Spawn on the surface of a mesh (area-weighted).
    MeshSurface {
        /// Handle to the mesh whose surface is sampled.
        mesh: Handle<Mesh>,
    },
}

impl PartialEq for EmitterShape3D {
    fn eq(&self, other: &Self) -> bool {
        use EmitterShape3D::*;
        match (self, other) {
            (Point, Point) => true,
            (Sphere { radius: a }, Sphere { radius: b }) => a == b,
            (Hemisphere { radius: a }, Hemisphere { radius: b }) => a == b,
            (
                Cone {
                    angle: a0,
                    radius: a1,
                    length: a2,
                },
                Cone {
                    angle: b0,
                    radius: b1,
                    length: b2,
                },
            ) => a0 == b0 && a1 == b1 && a2 == b2,
            (Box { half_extents: a }, Box { half_extents: b }) => a == b,
            // Mesh handles compare by the asset they reference.
            (MeshSurface { mesh: a }, MeshSurface { mesh: b }) => a.id() == b.id(),
            _ => false,
        }
    }
}

/// 2D emitter shapes.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum EmitterShape2D {
    /// A single point at the origin.
    Point,
    /// Filled circle of the given radius (area-uniform spawn).
    Circle {
        /// Circle radius.
        radius: f32,
    },
    /// A horizontal edge centered at the origin, spanning `length` along `X`.
    Edge {
        /// Total length of the edge.
        length: f32,
    },
    /// Axis-aligned rectangle centered at the origin.
    Rectangle {
        /// Half the rectangle extents along each axis.
        half_extents: Vec2,
    },
}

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
            for tri in mesh.indices.chunks_exact(3) {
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
    pub fn triangle_count(&self) -> usize {
        self.triangles.len()
    }

    /// Total surface area (== the last triangle's cumulative area). The GPU spawn
    /// kernel draws a uniform `u in [0, total_area)` and binary-searches the
    /// per-triangle cumulative areas, exactly like the CPU [`sample`](Self::sample).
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

    /// Sample a `(position, unit_normal)` pair on the mesh surface.
    fn sample(&self, rng: &mut Rng) -> (Vec3, Vec3) {
        // Area-weighted triangle selection via the cumulative-area prefix sum.
        let target = rng.next_f32() * self.total_area;
        let idx = self
            .triangles
            .partition_point(|t| t.cumulative_area < target)
            .min(self.triangles.len() - 1);
        let tri = &self.triangles[idx];

        // Uniform barycentric coordinates over the triangle.
        let mut u = rng.next_f32();
        let mut v = rng.next_f32();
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
        if !self.entries.contains_key(&mesh_id) {
            let data = resolve_mesh_sample_data(server, mesh_id)?;
            self.entries.insert(mesh_id, data);
        }
        self.entries.get(&mesh_id)
    }

    /// Number of distinct meshes with cached sampling data.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the cache holds no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether a mesh id already has cached sampling data.
    pub fn contains(&self, mesh_id: AssetId) -> bool {
        self.entries.contains_key(&mesh_id)
    }
}

impl EmitterShape3D {
    /// Sample a `(local_position, unit_direction)` pair for a new particle.
    ///
    /// `mesh` supplies precomputed surface data for [`EmitterShape3D::MeshSurface`].
    /// If a mesh shape is sampled without data (or with empty data), it falls
    /// back to [`EmitterShape3D::Point`] behavior: position `ZERO` and a random
    /// unit-sphere direction. Returned directions are always unit length.
    pub fn sample(&self, rng: &mut Rng, mesh: Option<&MeshSampleData>) -> (Vec3, Vec3) {
        match self {
            EmitterShape3D::Point => (Vec3::ZERO, rng.unit_sphere()),

            EmitterShape3D::Sphere { radius } => {
                let dir = rng.unit_sphere();
                // Volume-uniform radius scaling: r * cbrt(rand()).
                let r = radius * rng.next_f32().cbrt();
                let pos = dir * r;
                // Outward from center; fall back to the sampled surface dir at
                // the exact center.
                let out = pos.normalize_or_zero();
                let out = if out == Vec3::ZERO { dir } else { out };
                (pos, out)
            }

            EmitterShape3D::Hemisphere { radius } => {
                let mut dir = rng.unit_sphere();
                // Reflect into the upper (+Y) hemisphere.
                if dir.y < 0.0 {
                    dir.y = -dir.y;
                }
                let r = radius * rng.next_f32().cbrt();
                let pos = dir * r;
                let out = pos.normalize_or_zero();
                let out = if out == Vec3::ZERO { dir } else { out };
                (pos, out)
            }

            EmitterShape3D::Cone {
                angle,
                radius,
                length: _,
            } => {
                // Position on the base disk (area-uniform).
                let theta = rng.next_f32() * std::f32::consts::TAU;
                let disk_r = radius * rng.next_f32().sqrt();
                let pos = Vec3::new(disk_r * theta.cos(), 0.0, disk_r * theta.sin());

                // Direction biased toward the +Y axis within the half-angle.
                let clamped_angle = angle.clamp(0.0, std::f32::consts::PI);
                // Uniform over the spherical cap: cos(phi) in [cos(angle), 1].
                let cos_angle = clamped_angle.cos();
                let cos_phi = rng.range(cos_angle, 1.0);
                let sin_phi = (1.0 - cos_phi * cos_phi).max(0.0).sqrt();
                let azimuth = rng.next_f32() * std::f32::consts::TAU;
                let dir = Vec3::new(sin_phi * azimuth.cos(), cos_phi, sin_phi * azimuth.sin());
                (pos, dir.normalize_or_zero())
            }

            EmitterShape3D::Box { half_extents } => {
                let pos = Vec3::new(
                    rng.range(-half_extents.x, half_extents.x),
                    rng.range(-half_extents.y, half_extents.y),
                    rng.range(-half_extents.z, half_extents.z),
                );
                // Direction = outward normal of a randomly chosen face.
                let dir = random_box_face_normal(rng);
                (pos, dir)
            }

            EmitterShape3D::MeshSurface { .. } => match mesh {
                Some(data) if data.triangle_count() > 0 => data.sample(rng),
                // Point fallback: never NaN.
                _ => (Vec3::ZERO, rng.unit_sphere()),
            },
        }
    }
}

impl EmitterShape2D {
    /// Sample a `(local_position, unit_direction)` pair for a new particle.
    ///
    /// Returned directions are always unit length.
    pub fn sample(&self, rng: &mut Rng) -> (Vec2, Vec2) {
        match self {
            EmitterShape2D::Point => (Vec2::ZERO, rng.unit_disk()),

            EmitterShape2D::Circle { radius } => {
                // Area-uniform: angle uniform, radius = sqrt(rand) * r.
                let angle = rng.next_f32() * std::f32::consts::TAU;
                let r = radius * rng.next_f32().sqrt();
                let pos = Vec2::new(r * angle.cos(), r * angle.sin());
                // Outward from center; fall back to a unit-circle dir at center.
                let dir = pos.normalize_or_zero();
                let dir = if dir == Vec2::ZERO {
                    Vec2::new(angle.cos(), angle.sin())
                } else {
                    dir
                };
                (pos, dir)
            }

            EmitterShape2D::Edge { length } => {
                let half = length * 0.5;
                let pos = Vec2::new(rng.range(-half, half), 0.0);
                // Perpendicular to the edge: 2D "up".
                (pos, Vec2::Y)
            }

            EmitterShape2D::Rectangle { half_extents } => {
                let pos = Vec2::new(
                    rng.range(-half_extents.x, half_extents.x),
                    rng.range(-half_extents.y, half_extents.y),
                );
                let dir = random_rect_face_normal(rng);
                (pos, dir)
            }
        }
    }
}

/// Pick one of the six axis-aligned box face normals uniformly at random.
fn random_box_face_normal(rng: &mut Rng) -> Vec3 {
    match rng.next_u32() % 6 {
        0 => Vec3::X,
        1 => Vec3::NEG_X,
        2 => Vec3::Y,
        3 => Vec3::NEG_Y,
        4 => Vec3::Z,
        _ => Vec3::NEG_Z,
    }
}

/// Pick one of the four axis-aligned rectangle edge normals uniformly.
fn random_rect_face_normal(rng: &mut Rng) -> Vec2 {
    match rng.next_u32() % 4 {
        0 => Vec2::X,
        1 => Vec2::NEG_X,
        2 => Vec2::Y,
        _ => Vec2::NEG_Y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_mesh::{BoundingBox, VertexFormat};
    use proptest::prelude::*;
    // Disambiguate from `proptest::prelude::Rng` (a re-exported trait).
    use super::Rng;

    fn quad_mesh() -> Mesh {
        // Two triangles forming a unit quad in the XZ plane, normal +Y.
        Mesh {
            positions: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 0.0, 1.0],
                [0.0, 0.0, 1.0],
            ],
            normals: vec![[0.0, 1.0, 0.0]; 4],
            uvs: Vec::new(),
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: vec![0, 1, 2, 0, 2, 3],
            bounds: BoundingBox {
                min: [0.0, 0.0, 0.0],
                max: [1.0, 0.0, 1.0],
            },
            vertex_format: VertexFormat::PositionNormal,
            lods: Vec::new(),
        }
    }

    #[test]
    fn point_3d_is_origin_unit_dir() {
        let mut rng = Rng::new(1);
        for _ in 0..100 {
            let (pos, dir) = EmitterShape3D::Point.sample(&mut rng, None);
            assert_eq!(pos, Vec3::ZERO);
            assert!((dir.length() - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn mesh_surface_without_data_falls_back_to_point() {
        let handle: Handle<Mesh> = Handle::new(AssetId::new());
        let shape = EmitterShape3D::MeshSurface { mesh: handle };
        let mut rng = Rng::new(2);
        for _ in 0..100 {
            let (pos, dir) = shape.sample(&mut rng, None);
            assert!(pos.is_finite());
            assert_eq!(pos, Vec3::ZERO);
            assert!(dir.is_finite());
            assert!((dir.length() - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn mesh_sample_data_from_empty_mesh_is_none() {
        let mesh = Mesh {
            positions: vec![[0.0, 0.0, 0.0]],
            normals: Vec::new(),
            uvs: Vec::new(),
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: Vec::new(),
            bounds: BoundingBox {
                min: [0.0; 3],
                max: [0.0; 3],
            },
            vertex_format: VertexFormat::Position,
            lods: Vec::new(),
        };
        assert!(MeshSampleData::from_mesh(&mesh).is_none());
    }

    #[test]
    fn mesh_surface_samples_on_quad() {
        let mesh = quad_mesh();
        let data = MeshSampleData::from_mesh(&mesh).expect("two triangles");
        assert_eq!(data.triangle_count(), 2);
        let handle: Handle<Mesh> = Handle::new(AssetId::new());
        let shape = EmitterShape3D::MeshSurface { mesh: handle };
        let mut rng = Rng::new(3);
        for _ in 0..1000 {
            let (pos, dir) = shape.sample(&mut rng, Some(&data));
            // On the quad: y == 0, x and z within [0, 1].
            assert!(pos.y.abs() < 1e-4);
            assert!((0.0..=1.0).contains(&pos.x));
            assert!((0.0..=1.0).contains(&pos.z));
            // Normal is +Y.
            assert!(dir.abs_diff_eq(Vec3::Y, 1e-4));
        }
    }

    #[test]
    fn gpu_triangles_pack_matches_cpu_sample_data() {
        // The packed GPU records must carry the SAME positions, normals, and
        // (monotonic) cumulative areas the CPU sampler uses, so the GPU kernel's
        // binary search + barycentric interpolation reproduce the CPU result.
        let mesh = quad_mesh();
        let data = MeshSampleData::from_mesh(&mesh).expect("two triangles");
        let tris = data.gpu_triangles();
        assert_eq!(tris.len(), data.triangle_count());
        assert_eq!(tris.len(), 2);

        // Stride must match the WGSL struct (six vec4 lanes = 96 bytes).
        assert_eq!(MESH_TRIANGLE_GPU_STRIDE, 96);
        assert_eq!(std::mem::size_of::<MeshTriangleGpu>(), 96);

        // Cumulative area is a non-decreasing prefix sum; the last entry equals
        // the reported total area (the value the kernel reads as `total_area`).
        let mut prev = 0.0_f32;
        for t in &tris {
            let cum = t.p0_area[3];
            assert!(cum >= prev, "cumulative area must be non-decreasing");
            prev = cum;
        }
        assert!((tris.last().unwrap().p0_area[3] - data.total_area()).abs() < 1e-6);
        // The unit quad has area 1.0 (two 0.5-area triangles).
        assert!((data.total_area() - 1.0).abs() < 1e-6);

        // Every packed vertex lies on the quad (y == 0, x/z in [0, 1]) and every
        // normal is +Y (the quad's authored normal).
        for t in &tris {
            for p in [t.p0_area, t.p1, t.p2] {
                assert!(p[1].abs() < 1e-6, "vertex y must be 0 on the quad");
                assert!((0.0..=1.0).contains(&p[0]));
                assert!((0.0..=1.0).contains(&p[2]));
            }
            for n in [t.n0, t.n1, t.n2] {
                assert!((n[0]).abs() < 1e-6 && (n[1] - 1.0).abs() < 1e-6 && (n[2]).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn gpu_triangles_without_normals_use_face_normal() {
        // A mesh with no normals: the CPU triplicates the face normal across the
        // three vertices, so the packed normals are all the face normal and the
        // GPU's interpolated normal collapses to it (matching the CPU).
        let mesh = Mesh {
            positions: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 0.0, 2.0]],
            normals: Vec::new(),
            uvs: Vec::new(),
            uv_sets: Vec::new(),
            colors: Vec::new(),
            tangents: Vec::new(),
            indices: vec![0, 1, 2],
            bounds: BoundingBox {
                min: [0.0, 0.0, 0.0],
                max: [2.0, 0.0, 2.0],
            },
            vertex_format: VertexFormat::Position,
            lods: Vec::new(),
        };
        let data = MeshSampleData::from_mesh(&mesh).expect("one triangle");
        let tris = data.gpu_triangles();
        assert_eq!(tris.len(), 1);
        // Face normal of a CCW triangle in the XZ plane (edge0 x edge1 = (2,0,0) x
        // (0,0,2) = (0, -4, 0)) normalizes to -Y; all three packed normals match.
        let n0 = [tris[0].n0[0], tris[0].n0[1], tris[0].n0[2]];
        for n in [tris[0].n0, tris[0].n1, tris[0].n2] {
            assert!((n[0] - n0[0]).abs() < 1e-6);
            assert!((n[1] - n0[1]).abs() < 1e-6);
            assert!((n[2] - n0[2]).abs() < 1e-6);
        }
        let nlen = (n0[0] * n0[0] + n0[1] * n0[1] + n0[2] * n0[2]).sqrt();
        assert!((nlen - 1.0).abs() < 1e-5, "face normal must be unit length");
    }

    #[test]
    fn mesh_sample_data_without_indices_uses_sequential() {
        let mut mesh = quad_mesh();
        // Drop indices; positions become two sequential triangles (6 verts).
        mesh.positions = vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 0.0, 1.0],
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 1.0],
            [0.0, 0.0, 1.0],
        ];
        mesh.normals = vec![[0.0, 1.0, 0.0]; 6];
        mesh.indices = Vec::new();
        let data = MeshSampleData::from_mesh(&mesh).expect("two triangles");
        assert_eq!(data.triangle_count(), 2);
    }

    #[test]
    fn edge_2d_dir_is_up() {
        let mut rng = Rng::new(4);
        let shape = EmitterShape2D::Edge { length: 4.0 };
        for _ in 0..100 {
            let (pos, dir) = shape.sample(&mut rng);
            assert!(pos.y.abs() < 1e-6);
            assert!((-2.0..=2.0).contains(&pos.x));
            assert_eq!(dir, Vec2::Y);
        }
    }

    #[test]
    fn box_face_normals_are_unit_axis() {
        let mut rng = Rng::new(5);
        let shape = EmitterShape3D::Box {
            half_extents: Vec3::new(1.0, 2.0, 3.0),
        };
        for _ in 0..1000 {
            let (pos, dir) = shape.sample(&mut rng, None);
            assert!(pos.x.abs() <= 1.0 + 1e-5);
            assert!(pos.y.abs() <= 2.0 + 1e-5);
            assert!(pos.z.abs() <= 3.0 + 1e-5);
            assert!((dir.length() - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn hemisphere_stays_in_upper_half() {
        let mut rng = Rng::new(6);
        let shape = EmitterShape3D::Hemisphere { radius: 2.0 };
        for _ in 0..1000 {
            let (pos, dir) = shape.sample(&mut rng, None);
            assert!(pos.y >= -1e-5, "pos.y = {}", pos.y);
            assert!(pos.length() <= 2.0 + 1e-4);
            assert!((dir.length() - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn rectangle_2d_within_extents() {
        let mut rng = Rng::new(8);
        let shape = EmitterShape2D::Rectangle {
            half_extents: Vec2::new(3.0, 5.0),
        };
        for _ in 0..1000 {
            let (pos, dir) = shape.sample(&mut rng);
            assert!(pos.x.abs() <= 3.0 + 1e-5);
            assert!(pos.y.abs() <= 5.0 + 1e-5);
            assert!((dir.length() - 1.0).abs() < 1e-5);
        }
    }

    proptest! {
        /// Sphere positions stay within the radius (volume-uniform spawn).
        #[test]
        fn sphere_positions_within_radius(radius in 0.1f32..100.0, seed: u64) {
            let mut rng = Rng::new(seed);
            let shape = EmitterShape3D::Sphere { radius };
            for _ in 0..1000 {
                let (pos, dir) = shape.sample(&mut rng, None);
                prop_assert!(pos.length() <= radius + 1e-4);
                prop_assert!((dir.length() - 1.0).abs() < 1e-4);
            }
        }

        /// Cone directions stay within the half-angle of the +Y axis.
        #[test]
        fn cone_directions_within_angle(
            angle in 0.05f32..(std::f32::consts::FRAC_PI_2),
            radius in 0.1f32..10.0,
            seed: u64,
        ) {
            let mut rng = Rng::new(seed);
            let shape = EmitterShape3D::Cone { angle, radius, length: 1.0 };
            let cos_angle = angle.cos();
            for _ in 0..1000 {
                let (_pos, dir) = shape.sample(&mut rng, None);
                let d = dir.dot(UP_3D);
                prop_assert!(d >= cos_angle - 1e-4, "dot {d} < cos(angle) {cos_angle}");
                prop_assert!((dir.length() - 1.0).abs() < 1e-4);
            }
        }

        /// Circle (2D) positions stay within the radius.
        #[test]
        fn circle_positions_within_radius(radius in 0.1f32..100.0, seed: u64) {
            let mut rng = Rng::new(seed);
            let shape = EmitterShape2D::Circle { radius };
            for _ in 0..1000 {
                let (pos, dir) = shape.sample(&mut rng);
                prop_assert!(pos.length() <= radius + 1e-4);
                prop_assert!((dir.length() - 1.0).abs() < 1e-4);
            }
        }
    }
}
