use bitflags::bitflags;
use serde::{Deserialize, Serialize};

pub const COPY_BUFFER_ALIGNMENT: u64 = 4;
pub const COPY_BYTES_PER_ROW_ALIGNMENT: u32 = 256;
pub const IMMEDIATE_DATA_ALIGNMENT: u32 = 4;
pub const VERTEX_BUFFER_OFFSET_ALIGNMENT: u64 = 4;
pub const INDIRECT_BUFFER_OFFSET_ALIGNMENT: u64 = 4;
pub const QUERY_RESOLVE_BUFFER_ALIGNMENT: u64 = 256;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Extent3d {
    pub width: u32,
    pub height: u32,
    pub depth_or_array_layers: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Origin3d {
    pub x: u32,
    pub y: u32,
    pub z: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Color {
    pub const TRANSPARENT: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };
    pub const BLACK: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    pub const WHITE: Self = Self {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
}

/// Describes the expected access pattern of a resource without selecting its placement.
///
/// A buffer `MAP_*` usage bit is the only declaration that requires a host-visible
/// allocation. It does not require coherent, cached, or device-local host-visible memory;
/// those remain backend allocator choices and may vary per adapter. Non-coherent memory is
/// valid when the backend performs the required flushes and invalidations.
///
/// Without a map usage bit, a CPU-oriented intent is only a hint. The backend may place the
/// resource in device-local memory and satisfy writes through its own staging. When a map bit
/// is present, the intent must match its direction: [`BufferUsages::MAP_READ`] requires
/// [`MemoryIntent::CpuReadback`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryIntent {
    /// Hints that the resource is expected to be accessed only by the GPU.
    ///
    /// This is not a placement guarantee.
    GpuOnly,
    /// Hints that CPU-provided data will be written once or infrequently.
    ///
    /// Without a map usage bit, the backend may use device-local memory and internal staging.
    CpuWriteOnce,
    /// Hints that CPU-provided data will be written often.
    ///
    /// Without a map usage bit, the backend may use device-local memory and internal staging.
    CpuWriteOften,
    /// Hints that the resource's data will be read back by the CPU.
    ///
    /// [`BufferUsages::MAP_READ`] requires this intent. Without that usage bit, this intent does
    /// not require a host-visible allocation.
    CpuReadback,
    /// Promises that a texture is used only as a transient attachment.
    ///
    /// This variant is texture-only and is a semantic promise, not a placement guarantee. The
    /// backend should prefer lazily allocated memory where available and silently fall back to
    /// ordinary device-local memory where it is not; unavailable lazy allocation must never make
    /// resource creation fail.
    TransientAttachment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureDimension {
    D1,
    D2,
    D3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureViewDimension {
    D1,
    D2,
    D2Array,
    Cube,
    CubeArray,
    D3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureAspect {
    All,
    StencilOnly,
    DepthOnly,
    /// The first plane of a multi-planar format: the luma of
    /// [`TextureFormat::Nv12`].
    Plane0,
    /// The second plane of a multi-planar format: the interleaved, subsampled
    /// chroma of [`TextureFormat::Nv12`].
    Plane1,
}

/// Which side of a buffer-texture copy the texture is on.
///
/// Some depth formats may be read into a buffer but not written from one, so
/// the copyable set is direction-dependent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextureCopySide {
    Source,
    Destination,
}

mod format;

pub use format::{AstcBlock, AstcChannel, TextureFormat, TextureFormatFamily, TextureSampleClass};

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct BufferUsages: u32 {
        const MAP_READ = 1 << 0;
        // Bit 1 is reserved because serialized buffer descriptors may carry raw usage bits.
        const COPY_SRC = 1 << 2;
        const COPY_DST = 1 << 3;
        const INDEX = 1 << 4;
        const VERTEX = 1 << 5;
        const UNIFORM = 1 << 6;
        const STORAGE = 1 << 7;
        const INDIRECT = 1 << 8;
        const QUERY_RESOLVE = 1 << 9;
    }
}

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct TextureFormatFeatures: u16 {
        const FILTERABLE = 1 << 0;
        const BLENDABLE = 1 << 1;
        const MULTISAMPLE_X2 = 1 << 2;
        const MULTISAMPLE_X4 = 1 << 3;
        const MULTISAMPLE_X8 = 1 << 4;
        const MULTISAMPLE_X16 = 1 << 5;
        const MULTISAMPLE_RESOLVE = 1 << 6;
        const STORAGE_READ_ONLY = 1 << 7;
        const STORAGE_WRITE_ONLY = 1 << 8;
        const STORAGE_READ_WRITE = 1 << 9;
        const COMPRESSED = 1 << 10;
        const STORAGE_ATOMIC = 1 << 11;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TextureFormatCapabilities {
    pub format: TextureFormat,
    pub allowed_usages: TextureUsages,
    pub features: TextureFormatFeatures,
}

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct TextureUsages: u32 {
        const COPY_SRC = 1 << 0;
        const COPY_DST = 1 << 1;
        const TEXTURE_BINDING = 1 << 2;
        const STORAGE_BINDING = 1 << 3;
        const RENDER_ATTACHMENT = 1 << 4;
    }
}

mod descriptors;

pub use descriptors::{
    AddressMode, BufferDescriptor, SamplerBorderColor, SamplerDescriptor, TextureDescriptor, TextureViewDescriptor,
};

#[cfg(test)]
#[path = "tests/resource/format/mod.rs"]
mod format_tests;

#[cfg(test)]
#[path = "tests/resource/mod.rs"]
mod tests;
