use acacia_gpu::{BufferUsages, TextureDimension, TextureFormat, TextureHandle};

/// Index into `RenderGraph::resources`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VirtualResourceId(pub(crate) u32);

/// How a graph texture is sized.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ResourceSizing {
    /// Fraction of viewport dimensions. 1.0 = full viewport, 0.5 = half-res.
    ViewportRelative(f32),
    /// Fraction of the native output viewport, independent of render scale.
    OutputRelative(f32),
    /// Match another texture's width and height, including imported textures.
    Matching {
        resource: VirtualResourceId,
        scale: f32,
    },
    /// Absolute pixel dimensions.
    Fixed { width: u32, height: u32 },
}

/// What kind of resource a virtual resource represents.
#[derive(Debug, Clone)]
pub enum VirtualResourceDesc {
    Texture {
        format: TextureFormat,
        sizing: ResourceSizing,
        dimension: TextureDimension,
        /// Array layers for `D2`, or the depth of a `D3` texture.
        depth_or_array_layers: u32,
    },
    Buffer {
        usage: BufferUsages,
        size: u64,
    },
    ImportedTexture {
        handle: TextureHandle,
    },
    ImportedBuffer {
        buffer: std::sync::Arc<crate::PersistentBuffer>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct PackedAlphaInputs {
    pub(crate) model: VirtualResourceId,
    pub(crate) depth: VirtualResourceId,
}

/// The continuous fields and exact metadata of an integer G-buffer carrier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PackedColorKind {
    Albedo,
    Normal,
    MetallicRoughness,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct PackedColorInputs {
    pub(crate) kind: PackedColorKind,
    pub(crate) depth: VirtualResourceId,
    pub(crate) normal: Option<VirtualResourceId>,
}

/// A virtual resource in the render graph. Tracks its description,
/// which pass writes it, and which passes read it.
pub struct VirtualResource {
    pub(crate) name: String,
    pub(crate) desc: VirtualResourceDesc,
    pub(crate) writer: Option<super::pass::PassId>,
    pub(crate) writers: Vec<super::pass::PassId>,
    pub(crate) readers: Vec<super::pass::PassId>,
    pub(crate) packed_alpha: Option<PackedAlphaInputs>,
    pub(crate) packed_color: Option<PackedColorInputs>,
}

#[cfg(test)]
#[path = "tests/resource/mod.rs"]
mod tests;
