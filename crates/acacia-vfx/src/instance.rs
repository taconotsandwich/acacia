//! GPU per-particle instance struct + its wgpu vertex layout, plus the CPU
//! path that packs a [`ParticleBuffer`] into a `Vec<ParticleInstance3D>`.
//!
//! This mirrors `acacia-render2d`'s `instance.rs`: a `#[repr(C)]` POD instance
//! struct, a packed-color helper, and a vertex-buffer layout consumed by the
//! billboard shader (`shaders/vfx/billboard.wgsl`). The billboard expansion
//! (camera-facing quad from a world-space center + size + rotation) happens in
//! the shader; the CPU side only emits one instance per live particle.

use acacia_gpu::api::{VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode};
use bytemuck::{Pod, Zeroable};
use glam::Vec4;

use crate::buffer::{ParticleBuffer, ParticleVec};

/// Per-instance data for one CPU particle, consumed by the billboard shader.
///
/// Layout (52 bytes, alignment 4):
/// ```text
///   0..12  position  [f32; 3]   world-space center
///  12..16  size      f32        world-space quad size (uniform)
///  16..20  color     u32        packed linear RGBA8 (see [`pack_color`])
///  20..24  rotation  f32        screen-space roll in radians
///  24..40  uv_rect   [f32; 4]   (u0, v0, u1, v1) atlas-normalized
///  40..52  velocity  [f32; 3]   world-space velocity (stretched billboards)
/// ```
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ParticleInstance3D {
    /// World-space particle center.
    pub position: [f32; 3],
    /// World-space (uniform) quad size.
    pub size: f32,
    /// Packed linear RGBA8 color (see [`pack_color`] / [`unpack_color`]).
    pub color: u32,
    /// Screen-space roll in radians.
    pub rotation: f32,
    /// Atlas-normalized UV rect `(u0, v0, u1, v1)`.
    pub uv_rect: [f32; 4],
    /// World-space velocity; a stretched billboard lengthens along it.
    pub velocity: [f32; 3],
}

// Compile-time layout assertions.
const _: () = assert!(
    std::mem::size_of::<ParticleInstance3D>() == 52,
    "ParticleInstance3D must be 52 bytes"
);
const _: () = assert!(
    std::mem::align_of::<ParticleInstance3D>() == 4,
    "ParticleInstance3D must be 4-byte aligned"
);

/// Default size used when an emitter's buffer has no `size` field enabled.
pub const DEFAULT_PARTICLE_SIZE: f32 = 1.0;

/// Default color (opaque white) used when an emitter's buffer has no `color`
/// field enabled. Packed RGBA8 = `0xFFFF_FFFF`.
pub const DEFAULT_PARTICLE_COLOR: u32 = 0xFFFF_FFFF;

/// The full-texture UV rect used when no texture-sheet frame applies.
pub const FULL_UV_RECT: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// Pack a linear `Vec4` color into a `u32` as RGBA8 (R in the low byte).
///
/// Each channel is clamped to `[0, 1]`, scaled to `[0, 255]` with round-to-
/// nearest, and packed little-endian-by-channel: `R | G<<8 | B<<16 | A<<24`.
/// The shader unpacks with `unpack4x8unorm`, which reads bytes in the same
/// order (x = low byte), so colors round-trip within 8-bit precision.
#[inline]
pub fn pack_color(color: Vec4) -> u32 {
    let r = (color.x.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let g = (color.y.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let b = (color.z.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let a = (color.w.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    r | (g << 8) | (b << 16) | (a << 24)
}

/// Unpack an RGBA8 `u32` back into a linear `Vec4` (inverse of [`pack_color`]).
///
/// Provided for round-trip testing and parity with the shader's
/// `unpack4x8unorm`.
#[inline]
#[cfg(test)]
pub fn unpack_color(packed: u32) -> Vec4 {
    let r = (packed & 0xFF) as f32 / 255.0;
    let g = ((packed >> 8) & 0xFF) as f32 / 255.0;
    let b = ((packed >> 16) & 0xFF) as f32 / 255.0;
    let a = ((packed >> 24) & 0xFF) as f32 / 255.0;
    Vec4::new(r, g, b, a)
}

/// Compute the atlas-normalized UV rect for sprite-sheet `frame` on a grid of
/// `(columns, rows)` cells.
///
/// Frames advance left-to-right, top-to-bottom (row-major), matching the
/// `TextureSheetAnimation` modifier's frame ordering. The frame index is
/// clamped to `[0, columns*rows)`. With a degenerate grid (`columns == 0` or
/// `rows == 0`) the full rect is returned.
///
/// V grows downward (top row is `v = 0`), matching the unit-quad UVs used by
/// the sprite/billboard shaders and standard top-left texture origin.
#[inline]
pub fn uv_rect_for_frame(frame: u32, columns: u32, rows: u32) -> [f32; 4] {
    if columns == 0 || rows == 0 {
        return FULL_UV_RECT;
    }
    // `columns`/`rows` come from deserialized asset data; saturate the product
    // so a hostile/huge grid can't overflow (panic in debug, wrap in release).
    // The zero case is already handled above, so `total >= 1` here.
    let total = columns.saturating_mul(rows);
    let frame = frame.min(total - 1);
    let col = frame % columns;
    let row = frame / columns;
    let cw = 1.0 / columns as f32;
    let ch = 1.0 / rows as f32;
    let u0 = col as f32 * cw;
    let v0 = row as f32 * ch;
    [u0, v0, u0 + cw, v0 + ch]
}

/// Build a `Vec<ParticleInstance3D>` from an emitter's particle buffer.
///
/// One instance per live particle (`buffer.count()`). Reads `positions`,
/// `velocities`, `sizes`, `colors`, `rotations`, and `custom_data` (slot `[0]`
/// = texture-sheet frame index). When an optional field is disabled the per-particle
/// default is used ([`DEFAULT_PARTICLE_SIZE`], [`DEFAULT_PARTICLE_COLOR`],
/// rotation `0.0`).
///
/// `sheet_grid` is the `(columns, rows)` of the effect's
/// `TextureSheetAnimation` modifier, or `None` when the effect has no sheet
/// animation. When `None` (or the buffer has no `custom_data`), every instance
/// gets [`FULL_UV_RECT`].
///
/// Positions are widened to `[f32; 3]` via [`ParticleVec::to_vec3`] so the 2D
/// (`Vec2`) and 3D (`Vec3`) buffers share this one builder (2D particles land
/// on the `z = 0` plane).
#[cfg(test)]
pub fn build_instances<V: ParticleVec>(
    buffer: &ParticleBuffer<V>,
    sheet_grid: Option<(u32, u32)>,
) -> Vec<ParticleInstance3D> {
    let count = buffer.count() as usize;
    let mut out = Vec::with_capacity(count);
    build_instances_into(buffer, sheet_grid, &mut out);
    out
}

/// Fill `out` with GPU instances from an emitter's particle buffer.
///
/// This is the allocation-reusing form used by the per-frame renderer. It
/// preserves `out`'s capacity across frames and only grows when the emitter's
/// live particle count exceeds the previous high-water mark.
pub(crate) fn build_instances_into<V: ParticleVec>(
    buffer: &ParticleBuffer<V>,
    sheet_grid: Option<(u32, u32)>,
    out: &mut Vec<ParticleInstance3D>,
) {
    let count = buffer.count() as usize;
    out.clear();
    if out.capacity() < count {
        out.reserve(count - out.capacity());
    }

    let positions = buffer.positions();
    let velocities = buffer.velocities();
    let sizes = buffer.sizes();
    let colors = buffer.colors();
    let rotations = buffer.rotations();
    let custom = buffer.custom_data();

    for i in 0..count {
        let position = positions[i].to_vec3().to_array();
        let size = sizes.map(|s| s[i]).unwrap_or(DEFAULT_PARTICLE_SIZE);
        let color = colors
            .map(|c| pack_color(c[i]))
            .unwrap_or(DEFAULT_PARTICLE_COLOR);
        let rotation = rotations.map(|r| r[i]).unwrap_or(0.0);

        let uv_rect = match (sheet_grid, custom) {
            (Some((cols, rows)), Some(data)) => {
                let frame = data[i][0].max(0.0) as u32;
                uv_rect_for_frame(frame, cols, rows)
            }
            _ => FULL_UV_RECT,
        };

        out.push(ParticleInstance3D {
            position,
            size,
            color,
            rotation,
            uv_rect,
            velocity: velocities[i].to_vec3().to_array(),
        });
    }
}

/// wgpu vertex buffer layout for [`ParticleInstance3D`]. The shader binds it at
/// vertex slot 1 (slot 0 is the shared unit-quad mesh, locations 0..1).
pub fn vertex_buffer_layout() -> VertexBufferLayout<'static> {
    // Attribute locations 2..6 and 8 (slot-0 vertices use 0..1 and 7).
    const ATTRS: &[VertexAttribute] = &[
        // position -> @location(2)
        VertexAttribute {
            format: VertexFormat::Float32x3,
            offset: 0,
            shader_location: 2,
        },
        // size -> @location(3)
        VertexAttribute {
            format: VertexFormat::Float32,
            offset: 12,
            shader_location: 3,
        },
        // color -> @location(4) (packed u32, unpacked in-shader)
        VertexAttribute {
            format: VertexFormat::Uint32,
            offset: 16,
            shader_location: 4,
        },
        // rotation -> @location(5)
        VertexAttribute {
            format: VertexFormat::Float32,
            offset: 20,
            shader_location: 5,
        },
        // uv_rect -> @location(6)
        VertexAttribute {
            format: VertexFormat::Float32x4,
            offset: 24,
            shader_location: 6,
        },
        // velocity -> @location(8)
        VertexAttribute {
            format: VertexFormat::Float32x3,
            offset: 40,
            shader_location: 8,
        },
    ];

    VertexBufferLayout {
        array_stride: std::mem::size_of::<ParticleInstance3D>() as u64,
        step_mode: VertexStepMode::Instance,
        attributes: ATTRS,
    }
}

#[cfg(test)]
#[path = "tests/instance/mod.rs"]
mod tests;
