//! Vertex layout for authored instanced meshes drawn by `draw_gpu.wgsl`.

use bytemuck::{Pod, Zeroable};

/// One vertex of an authored mesh drawn for `RenderMode::Mesh` particles.
///
/// The GPU particle mesh pipeline binds this at slot 0 and pulls each
/// particle's position, size, rotation and color from storage buffers.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct VfxGeometryVertex {
    /// Vertex position in mesh-local space.
    pub position: [f32; 3],
    /// Texture coordinate, sampled through the emitter's particle texture.
    pub uv: [f32; 2],
    /// Linear RGBA vertex color, multiplied into the particle's tint.
    pub color: [f32; 4],
}

const _: () = assert!(
    std::mem::size_of::<VfxGeometryVertex>() == 36,
    "VfxGeometryVertex must be 36 bytes"
);

const _: () = assert!(
    std::mem::align_of::<VfxGeometryVertex>() == 4,
    "VfxGeometryVertex must be 4-byte aligned"
);
