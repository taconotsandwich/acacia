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
//! * **Mesh** — the mesh source copies an authored mesh into the
//!   same vertex form in *local* space, and the draw issues one instance per
//!   particle, each placing the mesh at that particle's position/size/rotation.
//!
//! Geometry builders consume plain data and are testable without a GPU.

use bytemuck::{Pod, Zeroable};
use glam::{Vec3, Vec4};

use crate::buffer::{ParticleBuffer, ParticleVec, TRAIL_SAMPLES};
use crate::instance::{DEFAULT_PARTICLE_SIZE, FULL_UV_RECT};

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
#[cfg(test)]
pub const TRAIL_VERTICES_PER_PARTICLE: usize = TRAIL_SAMPLES * 2;

/// Indices [`build_trail_geometry`] emits per particle: two triangles for each
/// segment between consecutive samples.
#[cfg(test)]
pub const TRAIL_INDICES_PER_PARTICLE: usize = (TRAIL_SAMPLES - 1) * 6;

/// How [`build_trail_ribbons`] shapes each particle's ribbon.
pub(crate) struct TrailStyle<'a, V> {
    /// The camera's view axis; each ribbon widens across it.
    pub facing: Vec3,
    /// Particle `p`'s width at ribbon position `t` (`0` at the head, `1` at
    /// the tail), in multiples of its size.
    pub width: &'a dyn Fn(usize, f32) -> f32,
    /// The order the ribbons are emitted in, as particle indices; empty for
    /// storage order.
    pub order: &'a [u32],
    /// Moves a stored sample into world space (identity unless the emitter
    /// simulates in its own frame).
    pub to_world: &'a dyn Fn(V) -> V,
}

/// Build the ribbon strip for every live particle in `particles`, full width
/// along its whole length, in storage order, with samples taken as world
/// space.
///
/// See [`build_trail_ribbons`] for the shape of each strip.
#[cfg(test)]
pub fn build_trail_geometry<V: ParticleVec>(
    particles: &ParticleBuffer<V>,
    facing: Vec3,
    vertices: &mut Vec<VfxGeometryVertex>,
    indices: &mut Vec<u32>,
) {
    let style = TrailStyle {
        facing,
        width: &|_, _| 1.0,
        order: &[],
        to_world: &|sample| sample,
    };
    build_trail_ribbons(particles, &style, vertices, indices);
}

/// Build the ribbon strip for every live particle in `particles`.
///
/// Each particle contributes one connected strip through its recorded
/// positions (newest sample first). At every sample the strip is widened along
/// the axis perpendicular to both the local travel direction and the style's
/// `facing` (the camera's view axis), so the ribbon presents its width to the
/// viewer instead of collapsing to a line. Consecutive samples share their
/// edge vertices' positions, which is what makes the result a strip rather
/// than a row of disconnected quads.
///
/// The width at each sample is the particle's size times the style's `width`
/// there. Alpha fades from the particle's own at the head to zero at the
/// tail, so a ribbon never ends in a hard edge.
///
/// `vertices` / `indices` are cleared first and reused across frames. A buffer
/// with no trail history recorded yields no geometry.
pub(crate) fn build_trail_ribbons<V: ParticleVec>(
    particles: &ParticleBuffer<V>,
    style: &TrailStyle<'_, V>,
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
    let facing = style.facing.normalize_or_zero();
    let facing = if facing == Vec3::ZERO {
        Vec3::Z
    } else {
        facing
    };
    // Used until a sample has a travel direction of its own, so a particle
    // that has not moved yet still gets a ribbon with width.
    let default_side = facing.any_orthonormal_vector();

    let last = TRAIL_SAMPLES - 1;
    let ribbons = if style.order.is_empty() {
        trails.len()
    } else {
        style.order.len()
    };
    for k in 0..ribbons {
        let p = style.order.get(k).map_or(k, |&p| p as usize);
        let Some(stored) = trails.get(p) else {
            continue;
        };
        let samples = stored.map(|sample| (style.to_world)(sample).to_vec3());
        let size = sizes.map_or(DEFAULT_PARTICLE_SIZE, |s| s[p]);
        let color = colors.map_or(Vec4::ONE, |c| c[p]);
        let base = vertices.len() as u32;
        let mut side = default_side;
        for (j, here) in samples.iter().enumerate() {
            // Central difference between the neighbouring samples: the local
            // travel direction, clamped to a forward/backward difference at the
            // two ends of the history.
            let ahead = samples[j.saturating_sub(1)];
            let behind = samples[(j + 1).min(last)];
            let across = (ahead - behind).cross(facing);
            if across.length_squared() > f32::EPSILON {
                side = across.normalize();
            }
            let t = j as f32 / last as f32;
            let half = size * (style.width)(p, t) * 0.5;
            let edge_color = [color.x, color.y, color.z, color.w * (1.0 - t)];
            vertices.push(VfxGeometryVertex {
                position: (*here - side * half).into(),
                uv: [FULL_UV_RECT[0], t],
                color: edge_color,
            });
            vertices.push(VfxGeometryVertex {
                position: (*here + side * half).into(),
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

#[cfg(test)]
#[path = "tests/geometry/mod.rs"]
mod tests;
