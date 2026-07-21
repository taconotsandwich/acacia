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
/// Layout (32 bytes, alignment 4):
/// ```text
///   0..12  position  [f32; 3]   world-space center
///  12..16  size      f32        world-space quad size (uniform)
///  16..20  color     u32        packed linear RGBA8 (see [`pack_color`])
///  20..24  rotation  f32        screen-space roll in radians
///  24..40  uv_rect   [f32; 4]   (u0, v0, u1, v1) atlas-normalized
/// ```
///
/// Note: with `uv_rect` the struct is 40 bytes, not the 32 quoted in the spec
/// prose — `[f32; 4]` for the UV rect costs 16 bytes. The fields exactly match
/// the spec's named set (position, size, color, rotation, uv_rect); the size
/// note in the spec ("~32 bytes") predates folding the full UV rect in. We
/// keep the full rect so texture-sheet frames work without a second lookup.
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
}

// Compile-time layout assertions.
const _: () = assert!(
    std::mem::size_of::<ParticleInstance3D>() == 40,
    "ParticleInstance3D must be 40 bytes"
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
/// `sizes`, `colors`, `rotations`, and `custom_data` (slot `[0]` = texture-
/// sheet frame index). When an optional field is disabled the per-particle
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
        });
    }
}

/// wgpu vertex buffer layout for [`ParticleInstance3D`]. The shader binds it at
/// vertex slot 1 (slot 0 is the shared unit-quad mesh, locations 0..1).
pub fn vertex_buffer_layout() -> VertexBufferLayout<'static> {
    // Attribute locations 2..6 (slot-0 unit quad uses 0..1).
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
    ];

    VertexBufferLayout {
        array_stride: std::mem::size_of::<ParticleInstance3D>() as u64,
        step_mode: VertexStepMode::Instance,
        attributes: ATTRS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Vec2, Vec3};

    #[test]
    fn size_and_align_are_pinned() {
        assert_eq!(std::mem::size_of::<ParticleInstance3D>(), 40);
        assert_eq!(std::mem::align_of::<ParticleInstance3D>(), 4);
    }

    #[test]
    fn pack_color_white_and_black() {
        assert_eq!(pack_color(Vec4::ONE), 0xFFFF_FFFF);
        assert_eq!(pack_color(Vec4::new(0.0, 0.0, 0.0, 0.0)), 0x0000_0000);
        // Opaque black: alpha byte set, rgb zero.
        assert_eq!(pack_color(Vec4::new(0.0, 0.0, 0.0, 1.0)), 0xFF00_0000);
    }

    #[test]
    fn pack_color_channel_order_is_rgba_low_to_high() {
        // Pure red -> low byte only.
        assert_eq!(pack_color(Vec4::new(1.0, 0.0, 0.0, 0.0)), 0x0000_00FF);
        // Pure green -> second byte.
        assert_eq!(pack_color(Vec4::new(0.0, 1.0, 0.0, 0.0)), 0x0000_FF00);
        // Pure blue -> third byte.
        assert_eq!(pack_color(Vec4::new(0.0, 0.0, 1.0, 0.0)), 0x00FF_0000);
        // Pure alpha -> high byte.
        assert_eq!(pack_color(Vec4::new(0.0, 0.0, 0.0, 1.0)), 0xFF00_0000);
    }

    #[test]
    fn pack_color_clamps_out_of_range() {
        // Negative and >1 channels clamp to [0, 255].
        let packed = pack_color(Vec4::new(-1.0, 2.0, 0.5, 10.0));
        let c = unpack_color(packed);
        assert_eq!(c.x, 0.0);
        assert_eq!(c.y, 1.0);
        assert!((c.z - 128.0 / 255.0).abs() < 1e-6);
        assert_eq!(c.w, 1.0);
    }

    #[test]
    fn pack_unpack_round_trips_within_8bit() {
        // A spread of values should round-trip to within one 8-bit step.
        let cases = [
            Vec4::new(0.0, 0.25, 0.5, 0.75),
            Vec4::new(0.1, 0.2, 0.3, 0.4),
            Vec4::new(0.95, 0.05, 0.6, 1.0),
            Vec4::new(1.0, 1.0, 1.0, 1.0),
        ];
        let eps = 1.0 / 255.0 + 1e-6;
        for c in cases {
            let back = unpack_color(pack_color(c));
            assert!((back.x - c.x).abs() <= eps, "r {c:?} -> {back:?}");
            assert!((back.y - c.y).abs() <= eps, "g {c:?} -> {back:?}");
            assert!((back.z - c.z).abs() <= eps, "b {c:?} -> {back:?}");
            assert!((back.w - c.w).abs() <= eps, "a {c:?} -> {back:?}");
        }
    }

    #[test]
    fn uv_rect_full_when_grid_degenerate() {
        assert_eq!(uv_rect_for_frame(0, 0, 4), FULL_UV_RECT);
        assert_eq!(uv_rect_for_frame(3, 4, 0), FULL_UV_RECT);
    }

    #[test]
    fn uv_rect_first_frame_top_left_cell() {
        // 4x4 grid, frame 0 -> top-left quarter-width cell.
        let r = uv_rect_for_frame(0, 4, 4);
        assert_eq!(r, [0.0, 0.0, 0.25, 0.25]);
    }

    #[test]
    fn uv_rect_advances_row_major() {
        // 4 columns, 2 rows. Frame 5 = row 1, col 1.
        let r = uv_rect_for_frame(5, 4, 2);
        let cw = 0.25;
        let ch = 0.5;
        assert!((r[0] - cw).abs() < 1e-6, "u0");
        assert!((r[1] - ch).abs() < 1e-6, "v0");
        assert!((r[2] - 2.0 * cw).abs() < 1e-6, "u1");
        assert!((r[3] - 2.0 * ch).abs() < 1e-6, "v1");
    }

    #[test]
    fn uv_rect_clamps_overflow_frame() {
        // 2x2 grid has 4 frames; frame 99 clamps to the last (index 3).
        let last = uv_rect_for_frame(3, 2, 2);
        let clamped = uv_rect_for_frame(99, 2, 2);
        assert_eq!(last, clamped);
    }

    #[test]
    fn uv_rect_huge_grid_does_not_overflow() {
        // 65536 * 65536 overflows u32; the saturating multiply must not panic
        // and still returns a finite, in-bounds UV rect.
        let r = uv_rect_for_frame(0, 65536, 65536);
        assert!(r.iter().all(|c| c.is_finite()));
        assert!((r[0] - 0.0).abs() < 1e-9 && (r[1] - 0.0).abs() < 1e-9);
    }

    #[test]
    fn build_instances_count_matches_live_particles() {
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(8);
        buf.push(Vec3::new(1.0, 2.0, 3.0), Vec3::ZERO, 1.0);
        buf.push(Vec3::new(4.0, 5.0, 6.0), Vec3::ZERO, 1.0);
        let instances = build_instances(&buf, None);
        assert_eq!(instances.len(), 2);
        assert_eq!(instances[0].position, [1.0, 2.0, 3.0]);
        assert_eq!(instances[1].position, [4.0, 5.0, 6.0]);
    }

    #[test]
    fn build_instances_into_reuses_output_capacity() {
        let mut large = ParticleBuffer::<Vec3>::with_capacity(8);
        large.push(Vec3::new(1.0, 2.0, 3.0), Vec3::ZERO, 1.0);
        large.push(Vec3::new(4.0, 5.0, 6.0), Vec3::ZERO, 1.0);

        let mut out = Vec::new();
        build_instances_into(&large, None, &mut out);
        assert_eq!(out.len(), 2);
        let capacity = out.capacity();
        assert!(capacity >= 2);

        let mut small = ParticleBuffer::<Vec3>::with_capacity(1);
        small.push(Vec3::new(7.0, 8.0, 9.0), Vec3::ZERO, 1.0);
        build_instances_into(&small, None, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out.capacity(), capacity);
        assert_eq!(out[0].position, [7.0, 8.0, 9.0]);
    }

    #[test]
    fn build_instances_uses_defaults_when_optional_fields_off() {
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(2);
        buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
        let instances = build_instances(&buf, None);
        assert_eq!(instances.len(), 1);
        assert_eq!(instances[0].size, DEFAULT_PARTICLE_SIZE);
        assert_eq!(instances[0].color, DEFAULT_PARTICLE_COLOR);
        assert_eq!(instances[0].rotation, 0.0);
        assert_eq!(instances[0].uv_rect, FULL_UV_RECT);
    }

    #[test]
    fn build_instances_reads_optional_fields_when_enabled() {
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(2);
        buf.enable_size();
        buf.enable_color();
        buf.enable_rotation();
        buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
        buf.sizes_mut().unwrap()[0] = 3.5;
        buf.colors_mut().unwrap()[0] = Vec4::new(1.0, 0.0, 0.0, 1.0);
        buf.rotations_mut().unwrap()[0] = 0.75;

        let instances = build_instances(&buf, None);
        assert_eq!(instances[0].size, 3.5);
        assert_eq!(
            instances[0].color,
            pack_color(Vec4::new(1.0, 0.0, 0.0, 1.0))
        );
        assert_eq!(instances[0].rotation, 0.75);
    }

    #[test]
    fn build_instances_uv_rect_from_sheet_frame() {
        // Buffer with custom_data slot[0] = frame index, 4x4 sheet grid.
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(2);
        buf.enable_custom_data();
        buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
        buf.custom_data_mut().unwrap()[0][0] = 5.0; // frame 5

        let instances = build_instances(&buf, Some((4, 4)));
        assert_eq!(instances[0].uv_rect, uv_rect_for_frame(5, 4, 4));
        // Sanity: frame 5 in a 4-wide grid is row 1, col 1.
        assert_eq!(instances[0].uv_rect, [0.25, 0.25, 0.5, 0.5]);
    }

    #[test]
    fn build_instances_full_uv_when_grid_but_no_custom_data() {
        // Sheet grid supplied but the buffer never enabled custom_data: full rect.
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(2);
        buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
        let instances = build_instances(&buf, Some((4, 4)));
        assert_eq!(instances[0].uv_rect, FULL_UV_RECT);
    }

    #[test]
    fn build_instances_2d_lands_on_z_zero_plane() {
        let mut buf = ParticleBuffer::<Vec2>::with_capacity(2);
        buf.push(Vec2::new(7.0, 8.0), Vec2::ZERO, 1.0);
        let instances = build_instances(&buf, None);
        assert_eq!(instances[0].position, [7.0, 8.0, 0.0]);
    }

    #[test]
    fn vertex_layout_stride_matches_struct_size() {
        let layout = vertex_buffer_layout();
        assert_eq!(layout.array_stride, 40);
        assert_eq!(layout.step_mode, VertexStepMode::Instance);
        assert_eq!(layout.attributes.len(), 5);
    }
}
