use bitflags::bitflags;
use serde::{Deserialize, Serialize};

use crate::{
    BindGroupLayoutHandle, BufferHandle, SamplerHandle, TextureFormat, TextureViewDimension, TextureViewHandle,
};

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct ShaderStages: u8 {
        const VERTEX = 1 << 0;
        const FRAGMENT = 1 << 1;
        const COMPUTE = 1 << 2;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BufferBindingType {
    Uniform,
    Storage { read_only: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SamplerBindingType {
    Filtering,
    NonFiltering,
    Comparison,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TextureSampleType {
    Float { filterable: bool },
    Depth,
    Sint,
    Uint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StorageTextureAccess {
    WriteOnly,
    ReadOnly,
    ReadWrite,
    Atomic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BindingType {
    Buffer {
        ty: BufferBindingType,
        has_dynamic_offset: bool,
        min_binding_size: Option<u64>,
    },
    Sampler(SamplerBindingType),
    Texture {
        sample_type: TextureSampleType,
        view_dimension: TextureViewDimension,
        multisampled: bool,
    },
    StorageTexture {
        access: StorageTextureAccess,
        format: TextureFormat,
        view_dimension: TextureViewDimension,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BindGroupLayoutEntry {
    pub binding: u32,
    pub visibility: ShaderStages,
    pub ty: BindingType,
    pub count: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BindGroupLayoutDescriptor {
    pub label: Option<String>,
    pub entries: Vec<BindGroupLayoutEntry>,
}

impl BindGroupLayoutDescriptor {
    /// Creates an unlabeled bind group layout descriptor.
    #[must_use]
    pub fn new(entries: impl Into<Vec<BindGroupLayoutEntry>>) -> Self {
        Self {
            label: None,
            entries: entries.into(),
        }
    }

    /// Sets the debug label on this bind group layout descriptor.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BufferBinding {
    pub buffer: BufferHandle,
    pub offset: u64,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BindingResource {
    Buffer(BufferBinding),
    BufferArray(Vec<BufferBinding>),
    Sampler(SamplerHandle),
    SamplerArray(Vec<SamplerHandle>),
    TextureView(TextureViewHandle),
    TextureViewArray(Vec<TextureViewHandle>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindGroupEntry {
    pub binding: u32,
    pub resource: BindingResource,
}

/// How long a bind group is kept alive.
///
/// Backends that pool descriptor sets use this to keep per-frame sets separate
/// from cached sets so a long-lived bind group never pins a per-frame pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BindGroupLifetime {
    /// Used within the frame that creates it and dropped once that frame's
    /// submissions finish.
    Transient,
    /// Kept after the frame that creates it.
    Persistent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindGroupDescriptor {
    pub label: Option<String>,
    pub layout: BindGroupLayoutHandle,
    pub entries: Vec<BindGroupEntry>,
    pub lifetime: BindGroupLifetime,
}

#[cfg(test)]
#[path = "tests/binding/mod.rs"]
mod tests;
