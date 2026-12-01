use acacia_core::{CompareFunction, FilterMode};
use serde::{Deserialize, Serialize};

use super::{
    BufferUsages, Extent3d, MemoryIntent, TextureAspect, TextureDimension, TextureFormat, TextureUsages,
    TextureViewDimension,
};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BufferDescriptor {
    pub label: Option<String>,
    pub size: u64,
    pub usage: BufferUsages,
    pub memory: MemoryIntent,
}

impl BufferDescriptor {
    /// Creates a buffer descriptor, inferring [`MemoryIntent::CpuReadback`] when `MAP_READ` is set.
    #[must_use]
    pub fn new(size: u64, usage: BufferUsages) -> Self {
        let memory = if usage.contains(BufferUsages::MAP_READ) {
            MemoryIntent::CpuReadback
        } else {
            MemoryIntent::GpuOnly
        };
        Self {
            label: None,
            size,
            usage,
            memory,
        }
    }

    /// Creates a labeled buffer descriptor using [`Self::new`] defaults.
    #[must_use]
    pub fn labeled(label: impl Into<String>, size: u64, usage: BufferUsages) -> Self {
        Self::new(size, usage).with_label(label)
    }

    /// Sets the debug label on this buffer descriptor.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Overrides the memory placement intent on this buffer descriptor.
    #[must_use]
    pub const fn with_memory(mut self, memory: MemoryIntent) -> Self {
        self.memory = memory;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TextureDescriptor {
    pub label: Option<String>,
    pub size: Extent3d,
    pub mip_level_count: u32,
    pub sample_count: u32,
    pub dimension: TextureDimension,
    pub format: TextureFormat,
    pub usage: TextureUsages,
    pub memory: MemoryIntent,
    pub view_formats: Vec<TextureFormat>,
}

impl TextureDescriptor {
    /// Creates a GPU-only single-mip single-sample texture descriptor.
    #[must_use]
    pub fn new(size: Extent3d, dimension: TextureDimension, format: TextureFormat, usage: TextureUsages) -> Self {
        Self {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension,
            format,
            usage,
            memory: MemoryIntent::GpuOnly,
            view_formats: Vec::new(),
        }
    }

    /// Sets the debug label on this texture descriptor.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Sets the mip level count on this texture descriptor.
    #[must_use]
    pub const fn with_mip_level_count(mut self, mip_level_count: u32) -> Self {
        self.mip_level_count = mip_level_count;
        self
    }

    /// Sets the MSAA sample count on this texture descriptor.
    #[must_use]
    pub const fn with_sample_count(mut self, sample_count: u32) -> Self {
        self.sample_count = sample_count;
        self
    }

    /// Overrides the memory placement intent on this texture descriptor.
    #[must_use]
    pub const fn with_memory(mut self, memory: MemoryIntent) -> Self {
        self.memory = memory;
        self
    }

    /// Sets compatible alternate view formats for this texture descriptor.
    #[must_use]
    pub fn with_view_formats(mut self, view_formats: impl Into<Vec<TextureFormat>>) -> Self {
        self.view_formats = view_formats.into();
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TextureViewDescriptor {
    pub label: Option<String>,
    pub format: Option<TextureFormat>,
    pub dimension: Option<TextureViewDimension>,
    pub aspect: TextureAspect,
    pub base_mip_level: u32,
    pub mip_level_count: Option<u32>,
    pub base_array_layer: u32,
    pub array_layer_count: Option<u32>,
}

impl TextureViewDescriptor {
    /// Sets the debug label on this texture view descriptor.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
}

impl Default for TextureViewDescriptor {
    fn default() -> Self {
        Self {
            label: None,
            format: None,
            dimension: None,
            aspect: TextureAspect::All,
            base_mip_level: 0,
            mip_level_count: None,
            base_array_layer: 0,
            array_layer_count: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AddressMode {
    ClampToEdge,
    Repeat,
    MirrorRepeat,
    ClampToBorder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SamplerBorderColor {
    TransparentBlack,
    OpaqueBlack,
    OpaqueWhite,
    Zero,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SamplerDescriptor {
    pub label: Option<String>,
    pub address_mode_u: AddressMode,
    pub address_mode_v: AddressMode,
    pub address_mode_w: AddressMode,
    pub mag_filter: FilterMode,
    pub min_filter: FilterMode,
    pub mipmap_filter: FilterMode,
    pub lod_min_clamp: f32,
    pub lod_max_clamp: f32,
    pub compare: Option<CompareFunction>,
    pub border_color: Option<SamplerBorderColor>,
    pub max_anisotropy: u16,
}

impl SamplerDescriptor {
    /// Sets the debug label on this sampler descriptor.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
}

impl Default for SamplerDescriptor {
    fn default() -> Self {
        Self {
            label: None,
            address_mode_u: AddressMode::ClampToEdge,
            address_mode_v: AddressMode::ClampToEdge,
            address_mode_w: AddressMode::ClampToEdge,
            mag_filter: FilterMode::Nearest,
            min_filter: FilterMode::Nearest,
            mipmap_filter: FilterMode::Nearest,
            lod_min_clamp: 0.0,
            lod_max_clamp: 32.0,
            compare: None,
            border_color: None,
            max_anisotropy: 1,
        }
    }
}
