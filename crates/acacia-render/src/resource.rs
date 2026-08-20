use acacia_gpu::{BufferUsages, TextureFormat, TextureHandle};

/// Index into `RenderGraph::resources`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VirtualResourceId(pub(crate) u32);

/// How a texture resource is sized relative to the viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ResourceSizing {
    /// Fraction of viewport dimensions. 1.0 = full viewport, 0.5 = half-res.
    ViewportRelative(f32),
    /// Absolute pixel dimensions.
    Fixed { width: u32, height: u32 },
}

/// What kind of resource a virtual resource represents.
#[derive(Debug, Clone)]
pub enum VirtualResourceDesc {
    Texture {
        format: TextureFormat,
        sizing: ResourceSizing,
        /// Number of array layers. `1` for an ordinary 2D texture; `> 1` for an
        /// array target (`depth_or_array_layers` on the physical texture, whose
        /// default view is `D2Array`). Used by multiview passes.
        array_layers: u32,
    },
    Buffer {
        usage: BufferUsages,
        size: u64,
    },
    ImportedTexture {
        handle: TextureHandle,
    },
}

/// A virtual resource in the render graph. Tracks its description,
/// which pass writes it, and which passes read it.
pub struct VirtualResource {
    pub(crate) name: String,
    pub(crate) desc: VirtualResourceDesc,
    pub(crate) writer: Option<super::pass::PassId>,
    pub(crate) writers: Vec<super::pass::PassId>,
    pub(crate) readers: Vec<super::pass::PassId>,
}

#[cfg(test)]
#[path = "tests/resource/mod.rs"]
mod tests;
