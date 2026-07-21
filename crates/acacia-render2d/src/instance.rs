//! GPU per-sprite instance struct + its wgpu vertex layout.
//!
//! See `crates/acacia-render2d/src/shaders/sprite.wgsl` for the shader side.

use acacia_gpu::api::{VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode};
use bytemuck::{Pod, Zeroable};

/// Per-instance data in the sprite render feature's vertex buffer.
///
/// Layout (44 bytes, alignment 4):
/// ```text
///   0..12  affine2_row0  [f32; 3]
///  12..24  affine2_row1  [f32; 3]
///  24..32  region_uv     [u16; 4]   (unorm16)
///  32..36  pivot         [u16; 2]   (unorm16)
///  36..40  color         [u8;  4]   (sRGB)
///  40..44  flags_atlas   u32
/// ```
///
/// `affine2_row{0,1}` are rows of a 2×3 affine matrix: the first six floats of
/// `glam::Affine2`. The shader applies this to the quad corner after the
/// pivot offset.
///
/// `region_uv` packs `[u0, v0, u1, v1]` as unorm16 in atlas-relative
/// coordinates. Atlas size is capped at 8192 so unorm16 precision (1 / 65535)
/// is finer than 1/8192 — sub-texel sampling unaffected.
///
/// `pivot` is the effective pivot (asset's or override) packed as unorm16 in
/// `[0, 1]`. Exact since `0.5 * 65535 = 32767.5`, but adjacent texel
/// boundaries are well-separated at this precision.
///
/// `color` is sRGB-encoded `[r, g, b, a]`. The shader decodes to linear,
/// multiplies, and the blend stage handles pre-multiply vs straight alpha.
///
/// `flags_atlas` bit-packs:
/// ```text
///  bit 0       flip_x
///  bit 1       flip_y
///  bits 2..8   reserved
///  bits 8..32  atlas_index (per-frame dense index)
/// ```
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SpriteInstance {
    pub affine2_row0: [f32; 3],
    pub affine2_row1: [f32; 3],
    pub region_uv: [u16; 4],
    pub pivot: [u16; 2],
    pub color: [u8; 4],
    pub flags_atlas: u32,
}

// Compile-time layout assertions.
const _: () = assert!(
    std::mem::size_of::<SpriteInstance>() == 44,
    "SpriteInstance must be 44 bytes"
);
const _: () = assert!(
    std::mem::align_of::<SpriteInstance>() == 4,
    "SpriteInstance must be 4-byte aligned"
);

/// Bit constants for `flags_atlas`.
pub const INSTANCE_FLIP_X: u32 = 1 << 0;
pub const INSTANCE_FLIP_Y: u32 = 1 << 1;
pub const INSTANCE_ATLAS_SHIFT: u32 = 8;
pub const INSTANCE_ATLAS_MASK: u32 = 0x00FF_FFFF; // 24 bits

/// Pack `flip_x`, `flip_y`, and a 24-bit atlas index into the `flags_atlas`
/// field. The atlas index is silently clamped to 24 bits.
#[inline]
pub fn pack_flags_atlas(flip_x: bool, flip_y: bool, atlas_index: u32) -> u32 {
    let mut bits = 0u32;
    if flip_x {
        bits |= INSTANCE_FLIP_X;
    }
    if flip_y {
        bits |= INSTANCE_FLIP_Y;
    }
    bits |= (atlas_index & INSTANCE_ATLAS_MASK) << INSTANCE_ATLAS_SHIFT;
    bits
}

#[inline]
pub fn unpack_atlas_index(flags_atlas: u32) -> u32 {
    (flags_atlas >> INSTANCE_ATLAS_SHIFT) & INSTANCE_ATLAS_MASK
}

#[inline]
pub fn unpack_flip_x(flags_atlas: u32) -> bool {
    (flags_atlas & INSTANCE_FLIP_X) != 0
}

#[inline]
pub fn unpack_flip_y(flags_atlas: u32) -> bool {
    (flags_atlas & INSTANCE_FLIP_Y) != 0
}

/// Quantize an sRGB-float tint `[0, 1]` into the on-the-wire `[u8; 4]` slot.
#[inline]
pub fn quantize_color(srgb: [f32; 4]) -> [u8; 4] {
    [
        (srgb[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
        (srgb[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
        (srgb[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
        (srgb[3].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
    ]
}

/// Quantize a normalized `[0, 1]` value into a unorm16.
#[inline]
pub fn quantize_unorm16(v: f32) -> u16 {
    (v.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16
}

/// Pack a region rect `(u0, v0, u1, v1)` in atlas-relative `[0, 1]` coords
/// into a `[u16; 4]` unorm16 vector.
#[inline]
pub fn pack_region_uv(u0: f32, v0: f32, u1: f32, v1: f32) -> [u16; 4] {
    [
        quantize_unorm16(u0),
        quantize_unorm16(v0),
        quantize_unorm16(u1),
        quantize_unorm16(v1),
    ]
}

/// wgpu vertex buffer layout for `SpriteInstance`. The shader binds it at
/// vertex slot 1 (slot 0 is the shared unit-quad mesh).
pub fn vertex_buffer_layout() -> VertexBufferLayout<'static> {
    // Attribute locations 0..5 (location 6 would be next).
    const ATTRS: &[VertexAttribute] = &[
        // affine2_row0 -> @location(2) (locations 0..1 reserved for the unit quad)
        VertexAttribute {
            format: VertexFormat::Float32x3,
            offset: 0,
            shader_location: 2,
        },
        // affine2_row1 -> @location(3)
        VertexAttribute {
            format: VertexFormat::Float32x3,
            offset: 12,
            shader_location: 3,
        },
        // region_uv -> @location(4)
        VertexAttribute {
            format: VertexFormat::Unorm16x4,
            offset: 24,
            shader_location: 4,
        },
        // pivot -> @location(5)
        VertexAttribute {
            format: VertexFormat::Unorm16x2,
            offset: 32,
            shader_location: 5,
        },
        // color -> @location(6)
        VertexAttribute {
            format: VertexFormat::Unorm8x4,
            offset: 36,
            shader_location: 6,
        },
        // flags_atlas -> @location(7)
        VertexAttribute {
            format: VertexFormat::Uint32,
            offset: 40,
            shader_location: 7,
        },
    ];

    VertexBufferLayout {
        array_stride: std::mem::size_of::<SpriteInstance>() as u64,
        step_mode: VertexStepMode::Instance,
        attributes: ATTRS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_and_align_are_pinned() {
        assert_eq!(std::mem::size_of::<SpriteInstance>(), 44);
        assert_eq!(std::mem::align_of::<SpriteInstance>(), 4);
    }

    #[test]
    fn flags_atlas_round_trip() {
        let bits = pack_flags_atlas(true, false, 0x123456);
        assert!(unpack_flip_x(bits));
        assert!(!unpack_flip_y(bits));
        assert_eq!(unpack_atlas_index(bits), 0x123456);
    }

    #[test]
    fn flags_atlas_clamps_atlas_index_to_24_bits() {
        let bits = pack_flags_atlas(false, true, 0xFFFF_FFFF);
        assert_eq!(unpack_atlas_index(bits), 0x00FF_FFFF);
        assert!(unpack_flip_y(bits));
    }

    #[test]
    fn quantize_color_round_trip_white_and_black() {
        assert_eq!(quantize_color([1.0; 4]), [255; 4]);
        assert_eq!(quantize_color([0.0; 4]), [0; 4]);
    }

    #[test]
    fn quantize_color_clamps_out_of_range() {
        assert_eq!(quantize_color([-1.0, 0.0, 0.5, 2.0]), [0, 0, 128, 255]);
    }

    #[test]
    fn quantize_unorm16_endpoints_are_exact() {
        assert_eq!(quantize_unorm16(0.0), 0);
        assert_eq!(quantize_unorm16(1.0), 65535);
    }

    #[test]
    fn pack_region_uv_packs_four_values() {
        let r = pack_region_uv(0.0, 0.0, 1.0, 1.0);
        assert_eq!(r, [0, 0, 65535, 65535]);
    }

    #[test]
    fn vertex_layout_stride_matches_struct_size() {
        let layout = vertex_buffer_layout();
        assert_eq!(layout.array_stride, 44);
        assert_eq!(layout.step_mode, VertexStepMode::Instance);
        assert_eq!(layout.attributes.len(), 6);
    }
}
