use std::num::{NonZeroU32, NonZeroU64};

use super::object::BindGroupResource;
use super::{
    BindGroupLayout, Buffer, Sampler, ShaderStages, StorageTextureAccess, TextureFormat,
    TextureSampleType, TextureView, TextureViewDimension,
};

pub use acacia_rhi::{BufferBindingType, SamplerBindingType};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct BufferSize(NonZeroU64);

impl BufferSize {
    #[must_use]
    pub const fn new(value: u64) -> Option<Self> {
        match NonZeroU64::new(value) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }

    #[must_use]
    pub const fn get(self) -> u64 {
        self.0.get()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BindingType {
    Buffer {
        ty: BufferBindingType,
        has_dynamic_offset: bool,
        min_binding_size: Option<BufferSize>,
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

impl BindingType {
    fn to_rhi(self) -> acacia_rhi::BindingType {
        match self {
            Self::Buffer {
                ty,
                has_dynamic_offset,
                min_binding_size,
            } => acacia_rhi::BindingType::Buffer {
                ty,
                has_dynamic_offset,
                min_binding_size: min_binding_size.map(BufferSize::get),
            },
            Self::Sampler(value) => acacia_rhi::BindingType::Sampler(value),
            Self::Texture {
                sample_type,
                view_dimension,
                multisampled,
            } => acacia_rhi::BindingType::Texture {
                sample_type,
                view_dimension,
                multisampled,
            },
            Self::StorageTexture {
                access,
                format,
                view_dimension,
            } => acacia_rhi::BindingType::StorageTexture {
                access,
                format,
                view_dimension,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BindGroupLayoutEntry {
    pub binding: u32,
    pub visibility: ShaderStages,
    pub ty: BindingType,
    pub count: Option<NonZeroU32>,
}

impl BindGroupLayoutEntry {
    fn to_rhi(self) -> acacia_rhi::BindGroupLayoutEntry {
        acacia_rhi::BindGroupLayoutEntry {
            binding: self.binding,
            visibility: self.visibility,
            ty: self.ty.to_rhi(),
            count: self.count.map(NonZeroU32::get),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BindGroupLayoutDescriptor<'a> {
    pub label: Option<&'a str>,
    pub entries: &'a [BindGroupLayoutEntry],
}

impl BindGroupLayoutDescriptor<'_> {
    pub(crate) fn to_rhi(self) -> acacia_rhi::BindGroupLayoutDescriptor {
        acacia_rhi::BindGroupLayoutDescriptor {
            label: self.label.map(str::to_string),
            entries: self
                .entries
                .iter()
                .copied()
                .map(BindGroupLayoutEntry::to_rhi)
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BufferBinding<'a> {
    pub buffer: &'a Buffer,
    pub offset: u64,
    pub size: Option<BufferSize>,
}

impl BufferBinding<'_> {
    fn to_rhi(self) -> acacia_rhi::BufferBinding {
        acacia_rhi::BufferBinding {
            buffer: self.buffer.raw(),
            offset: self.offset,
            size: self.size.map(BufferSize::get),
        }
    }
}

#[derive(Debug, Clone)]
pub enum BindingResource<'a> {
    Buffer(BufferBinding<'a>),
    BufferArray(&'a [BufferBinding<'a>]),
    Sampler(&'a Sampler),
    SamplerArray(&'a [&'a Sampler]),
    TextureView(&'a TextureView),
    TextureViewArray(&'a [&'a TextureView]),
}

impl BindingResource<'_> {
    fn to_rhi(&self) -> acacia_rhi::BindingResource {
        match self {
            Self::Buffer(value) => acacia_rhi::BindingResource::Buffer(value.to_rhi()),
            Self::BufferArray(values) => acacia_rhi::BindingResource::BufferArray(
                values.iter().copied().map(BufferBinding::to_rhi).collect(),
            ),
            Self::Sampler(value) => acacia_rhi::BindingResource::Sampler(value.raw()),
            Self::SamplerArray(values) => acacia_rhi::BindingResource::SamplerArray(
                values.iter().map(|value| value.raw()).collect(),
            ),
            Self::TextureView(value) => acacia_rhi::BindingResource::TextureView(value.raw()),
            Self::TextureViewArray(values) => acacia_rhi::BindingResource::TextureViewArray(
                values.iter().map(|value| value.raw()).collect(),
            ),
        }
    }

    fn retain_into(&self, retained: &mut Vec<BindGroupResource>) {
        match self {
            Self::Buffer(value) => retained.push(BindGroupResource::Buffer {
                _buffer: value.buffer.clone(),
            }),
            Self::BufferArray(values) => {
                retained.extend(values.iter().map(|value| BindGroupResource::Buffer {
                    _buffer: value.buffer.clone(),
                }))
            }
            Self::Sampler(value) => retained.push(BindGroupResource::Sampler {
                _sampler: (*value).clone(),
            }),
            Self::SamplerArray(values) => {
                retained.extend(values.iter().map(|value| BindGroupResource::Sampler {
                    _sampler: (**value).clone(),
                }))
            }
            Self::TextureView(value) => {
                retained.push(BindGroupResource::TextureView {
                    _view: (*value).clone(),
                });
            }
            Self::TextureViewArray(values) => {
                retained.extend(values.iter().map(|value| BindGroupResource::TextureView {
                    _view: (**value).clone(),
                }))
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct BindGroupEntry<'a> {
    pub binding: u32,
    pub resource: BindingResource<'a>,
}

#[derive(Debug, Clone, Copy)]
pub struct BindGroupDescriptor<'a> {
    pub label: Option<&'a str>,
    pub layout: &'a BindGroupLayout,
    pub entries: &'a [BindGroupEntry<'a>],
}

impl BindGroupDescriptor<'_> {
    pub(crate) fn to_rhi(self) -> acacia_rhi::BindGroupDescriptor {
        acacia_rhi::BindGroupDescriptor {
            label: self.label.map(str::to_string),
            layout: self.layout.raw(),
            entries: self
                .entries
                .iter()
                .map(|entry| acacia_rhi::BindGroupEntry {
                    binding: entry.binding,
                    resource: entry.resource.to_rhi(),
                })
                .collect(),
        }
    }

    pub(crate) fn retained_resources(&self) -> Vec<BindGroupResource> {
        let mut retained = Vec::new();
        for entry in self.entries {
            entry.resource.retain_into(&mut retained);
        }
        retained
    }
}
