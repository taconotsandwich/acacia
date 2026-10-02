//! CPU-built vertex geometry for the two non-billboard particle render modes.
//!
//! [`RenderMode::Trail`](crate::effect::RenderMode::Trail) and
//! [`RenderMode::Mesh`](crate::effect::RenderMode::Mesh) both draw real
//! triangles instead of the shared unit quad, so both need a vertex stream the
//! billboard path does not have. They share one vertex type
//! ([`VfxGeometryVertex`]) and one pipeline, and differ only in where the
//! vertices come from and how many instances are drawn from them:
//!
//! * **Trail** — [`build_trail_geometry`] turns each particle's recorded
//!   position history into a connected ribbon strip in *world* space, so the
//!   draw issues a single identity instance over the whole emitter's ribbons.
//! * **Mesh** — [`build_mesh_geometry`] copies an authored [`Mesh`] into the
//!   same vertex form in *local* space, and the draw issues one instance per
//!   particle, each placing the mesh at that particle's position/size/rotation.
//!
//! Both builders are pure functions over plain data, so the geometry each mode
//! produces is unit-testable without a GPU.

use bytemuck::{Pod, Zeroable};
use glam::{Vec3, Vec4};

use crate::buffer::{ParticleBuffer, ParticleVec, TRAIL_SAMPLES};
use crate::instance::{DEFAULT_PARTICLE_SIZE, FULL_UV_RECT};
#[cfg(feature = "particles3d")]
use acacia_mesh::Mesh;

/// One vertex of a CPU-built geometry stream, bound at slot 0 of the geometry
/// pipeline: `@location(0) position`, `@location(1) uv`, `@location(7) color`.
///
/// Location 7 avoids the 2..6 block the per-instance
/// [`ParticleInstance3D`](crate::instance::ParticleInstance3D) occupies at slot
/// 1, so both slots feed the same vertex stage.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct VfxGeometryVertex {
    /// Vertex position. World-space for trail ribbons, mesh-local for meshes.
    pub position: [f32; 3],
    /// Texture coordinate, sampled through the emitter's particle texture.
    pub uv: [f32; 2],
    /// Linear RGBA vertex color, multiplied into the instance tint.
    pub color: [f32; 4],
}

const _: () = assert!(
    std::mem::size_of::<VfxGeometryVertex>() == 36,
    "VfxGeometryVertex must be 36 bytes"
);

/// Vertices [`build_trail_geometry`] emits per particle: the two ribbon edges
/// at each recorded sample.
pub const TRAIL_VERTICES_PER_PARTICLE: usize = TRAIL_SAMPLES * 2;

/// Indices [`build_trail_geometry`] emits per particle: two triangles for each
/// segment between consecutive samples.
pub const TRAIL_INDICES_PER_PARTICLE: usize = (TRAIL_SAMPLES - 1) * 6;

/// Build the ribbon strip for every live particle in `particles`.
///
/// Each particle contributes one connected strip through its recorded
/// positions (newest sample first). At every sample the strip is widened along
/// the axis perpendicular to both the local travel direction and `facing` (the
/// camera's view axis), so the ribbon presents its width to the viewer instead
/// of collapsing to a line. Consecutive samples share their edge vertices'
/// positions, which is what makes the result a strip rather than a row of
/// disconnected quads.
///
/// Width and alpha taper linearly to zero at the oldest sample, so a trail
/// fades out behind the particle. Both start from the particle's own authored
/// size and color, the same inputs the billboard path reads — the ribbon adds
/// no authored knobs of its own.
///
/// `vertices` / `indices` are cleared first and reused across frames. A buffer
/// with no trail history recorded yields no geometry.
pub fn build_trail_geometry<V: ParticleVec>(
    particles: &ParticleBuffer<V>,
    facing: Vec3,
    vertices: &mut Vec<VfxGeometryVertex>,
    indices: &mut Vec<u32>,
) {
    vertices.clear();
    indices.clear();
    let Some(trails) = particles.trails() else {
        return;
    };
    let sizes = particles.sizes();
    let colors = particles.colors();
    let facing = facing.normalize_or_zero();
    let facing = if facing == Vec3::ZERO {
        Vec3::Z
    } else {
        facing
    };
    // Used until a sample has a travel direction of its own, so a particle
    // that has not moved yet still gets a ribbon with width.
    let default_side = facing.any_orthonormal_vector();

    let last = TRAIL_SAMPLES - 1;
    for (p, samples) in trails.iter().enumerate() {
        let width = sizes.map_or(DEFAULT_PARTICLE_SIZE, |s| s[p]);
        let color = colors.map_or(Vec4::ONE, |c| c[p]);
        let base = vertices.len() as u32;
        let mut side = default_side;
        for (j, sample) in samples.iter().enumerate() {
            // Central difference between the neighbouring samples: the local
            // travel direction, clamped to a forward/backward difference at the
            // two ends of the history.
            let ahead = samples[j.saturating_sub(1)].to_vec3();
            let behind = samples[(j + 1).min(last)].to_vec3();
            let across = (ahead - behind).cross(facing);
            if across.length_squared() > f32::EPSILON {
                side = across.normalize();
            }
            // Taper: full width and alpha at the newest sample, zero at the
            // oldest, so the ribbon fades out behind the particle.
            let t = j as f32 / last as f32;
            let half = width * 0.5 * (1.0 - t);
            let edge_color = [color.x, color.y, color.z, color.w * (1.0 - t)];
            let here = sample.to_vec3();
            vertices.push(VfxGeometryVertex {
                position: (here - side * half).into(),
                uv: [FULL_UV_RECT[0], t],
                color: edge_color,
            });
            vertices.push(VfxGeometryVertex {
                position: (here + side * half).into(),
                uv: [FULL_UV_RECT[2], t],
                color: edge_color,
            });
        }
        // Two triangles per segment, each reusing the previous segment's far
        // edge as its own near edge — that shared pair is what connects the
        // strip.
        for segment in 0..last as u32 {
            let v = base + segment * 2;
            indices.extend_from_slice(&[v, v + 1, v + 2, v + 1, v + 3, v + 2]);
        }
    }
}

/// Copy an authored [`Mesh`] into the geometry vertex form the instanced
/// `Mesh` render mode draws.
///
/// Positions are kept in mesh-local space: the vertex stage places each copy
/// using the per-particle instance (position, size, rotation), which is what
/// makes this instancing rather than a per-particle CPU expansion. Missing UVs
/// default to the origin of the texture rect and missing vertex colors to
/// opaque white, so an untextured/uncolored mesh takes the emitter's own tint.
///
/// A mesh with no index buffer is drawn as a sequential triangle list. An index
/// buffer that references vertices the mesh does not have is discarded in
/// favour of that sequential list rather than handed to the GPU. The index
/// count is truncated to a whole number of triangles.
///
/// `vertices` / `indices` are cleared first.
#[cfg(feature = "particles3d")]
pub fn build_mesh_geometry(
    mesh: &Mesh,
    vertices: &mut Vec<VfxGeometryVertex>,
    indices: &mut Vec<u32>,
) {
    vertices.clear();
    indices.clear();
    vertices.reserve(mesh.positions.len());
    for (i, position) in mesh.positions.iter().enumerate() {
        vertices.push(VfxGeometryVertex {
            position: *position,
            uv: mesh
                .uvs
                .get(i)
                .copied()
                .unwrap_or([FULL_UV_RECT[0], FULL_UV_RECT[1]]),
            color: mesh.colors.get(i).copied().unwrap_or(Vec4::ONE.to_array()),
        });
    }
    let count = vertices.len() as u32;
    // An index that names a vertex the mesh does not have would make the GPU
    // read past the uploaded buffer, so a mesh with any such index is drawn as
    // a plain sequential list instead of being trusted.
    if mesh.indices.is_empty() || mesh.indices.iter().any(|index| *index >= count) {
        indices.extend(0..count);
    } else {
        indices.extend_from_slice(&mesh.indices);
    }
    indices.truncate(indices.len() - indices.len() % 3);
}

#[cfg(all(test, feature = "particles3d"))]
#[path = "tests/geometry/mesh_tests/mod.rs"]
mod mesh_tests;
#[cfg(test)]
#[path = "tests/geometry/mod.rs"]
mod tests;
