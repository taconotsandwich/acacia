use super::{
    AddressMode, BufferUsages, CompareFunction, Extent3d, FilterMode, MemoryIntent,
    MipmapFilterMode, SamplerBorderColor, TextureAspect, TextureDimension, TextureFormat,
    TextureUsages, TextureViewDimension,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BufferDescriptor<'a> {
    pub label: Option<&'a str>,
    pub size: u64,
    pub usage: BufferUsages,
    pub mapped_at_creation: bool,
}

impl BufferDescriptor<'_> {
    pub(crate) fn to_rhi(self, memory: Option<MemoryIntent>) -> acacia_rhi::BufferDescriptor {
        let memory = memory.unwrap_or_else(|| {
            if self.usage.contains(BufferUsages::MAP_READ) {
                MemoryIntent::CpuReadback
            } else if self.usage.contains(BufferUsages::MAP_WRITE) || self.mapped_at_creation {
                MemoryIntent::CpuWriteOften
            } else {
                MemoryIntent::GpuOnly
            }
        });
        acacia_rhi::BufferDescriptor {
            label: self.label.map(str::to_string),
            size: self.size,
            usage: self.usage,
            memory,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BufferInitDescriptor<'a> {
    pub label: Option<&'a str>,
    pub contents: &'a [u8],
    pub usage: BufferUsages,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextureDescriptor<'a> {
    pub label: Option<&'a str>,
    pub size: Extent3d,
    pub mip_level_count: u32,
    pub sample_count: u32,
    pub dimension: TextureDimension,
    pub format: TextureFormat,
    pub usage: TextureUsages,
    pub view_formats: &'a [TextureFormat],
}

impl TextureDescriptor<'_> {
    pub(crate) fn to_rhi(self, memory: MemoryIntent) -> acacia_rhi::TextureDescriptor {
        acacia_rhi::TextureDescriptor {
            label: self.label.map(str::to_string),
            size: self.size,
            mip_level_count: self.mip_level_count,
            sample_count: self.sample_count,
            dimension: self.dimension,
            format: self.format,
            usage: self.usage,
            memory,
            view_formats: self.view_formats.to_vec(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextureViewDescriptor<'a> {
    pub label: Option<&'a str>,
    pub format: Option<TextureFormat>,
    pub dimension: Option<TextureViewDimension>,
    pub usage: Option<TextureUsages>,
    pub aspect: TextureAspect,
    pub base_mip_level: u32,
    pub mip_level_count: Option<u32>,
    pub base_array_layer: u32,
    pub array_layer_count: Option<u32>,
}

impl TextureViewDescriptor<'_> {
    pub(crate) fn to_rhi(self) -> acacia_rhi::TextureViewDescriptor {
        acacia_rhi::TextureViewDescriptor {
            label: self.label.map(str::to_string),
            format: self.format,
            dimension: self.dimension,
            aspect: self.aspect,
            base_mip_level: self.base_mip_level,
            mip_level_count: self.mip_level_count,
            base_array_layer: self.base_array_layer,
            array_layer_count: self.array_layer_count,
        }
    }
}

impl Default for TextureViewDescriptor<'_> {
    fn default() -> Self {
        Self {
            label: None,
            format: None,
            dimension: None,
            usage: None,
            aspect: TextureAspect::All,
            base_mip_level: 0,
            mip_level_count: None,
            base_array_layer: 0,
            array_layer_count: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SamplerDescriptor<'a> {
    pub label: Option<&'a str>,
    pub address_mode_u: AddressMode,
    pub address_mode_v: AddressMode,
    pub address_mode_w: AddressMode,
    pub mag_filter: FilterMode,
    pub min_filter: FilterMode,
    pub mipmap_filter: MipmapFilterMode,
    pub lod_min_clamp: f32,
    pub lod_max_clamp: f32,
    pub compare: Option<CompareFunction>,
    pub anisotropy_clamp: u16,
    pub border_color: Option<SamplerBorderColor>,
}

impl SamplerDescriptor<'_> {
    pub(crate) fn to_rhi(self) -> acacia_rhi::SamplerDescriptor {
        acacia_rhi::SamplerDescriptor {
            label: self.label.map(str::to_string),
            address_mode_u: self.address_mode_u,
            address_mode_v: self.address_mode_v,
            address_mode_w: self.address_mode_w,
            mag_filter: self.mag_filter,
            min_filter: self.min_filter,
            mipmap_filter: self.mipmap_filter,
            lod_min_clamp: self.lod_min_clamp,
            lod_max_clamp: self.lod_max_clamp,
            compare: self.compare,
            border_color: self.border_color,
            max_anisotropy: self.anisotropy_clamp,
        }
    }
}

impl Default for SamplerDescriptor<'_> {
    fn default() -> Self {
        Self {
            label: None,
            address_mode_u: AddressMode::ClampToEdge,
            address_mode_v: AddressMode::ClampToEdge,
            address_mode_w: AddressMode::ClampToEdge,
            mag_filter: FilterMode::Nearest,
            min_filter: FilterMode::Nearest,
            mipmap_filter: MipmapFilterMode::Nearest,
            lod_min_clamp: 0.0,
            lod_max_clamp: 32.0,
            compare: None,
            anisotropy_clamp: 1,
            border_color: None,
        }
    }
}
