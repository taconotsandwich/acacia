use acacia_rhi::BindGroupLifetime;

use super::object::BindGroupResource;
use super::{BindGroupLayout, Buffer, Sampler, TextureView};

#[derive(Debug, Clone, Copy)]
pub struct BufferBinding<'a> {
    pub buffer: &'a Buffer,
    pub offset: u64,
    pub size: Option<u64>,
}

impl BufferBinding<'_> {
    fn to_rhi(self) -> acacia_rhi::BufferBinding {
        acacia_rhi::BufferBinding {
            buffer: self.buffer.raw(),
            offset: self.offset,
            size: self.size,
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
            Self::BufferArray(values) => {
                acacia_rhi::BindingResource::BufferArray(values.iter().copied().map(BufferBinding::to_rhi).collect())
            }
            Self::Sampler(value) => acacia_rhi::BindingResource::Sampler(value.raw()),
            Self::SamplerArray(values) => {
                acacia_rhi::BindingResource::SamplerArray(values.iter().map(|value| value.raw()).collect())
            }
            Self::TextureView(value) => acacia_rhi::BindingResource::TextureView(value.raw()),
            Self::TextureViewArray(values) => {
                acacia_rhi::BindingResource::TextureViewArray(values.iter().map(|value| value.raw()).collect())
            }
        }
    }

    fn retain_into(&self, retained: &mut Vec<BindGroupResource>) {
        match self {
            Self::Buffer(value) => retained.push(BindGroupResource::Buffer {
                _buffer: value.buffer.clone(),
            }),
            Self::BufferArray(values) => retained.extend(values.iter().map(|value| BindGroupResource::Buffer {
                _buffer: value.buffer.clone(),
            })),
            Self::Sampler(value) => retained.push(BindGroupResource::Sampler {
                _sampler: (*value).clone(),
            }),
            Self::SamplerArray(values) => retained.extend(values.iter().map(|value| BindGroupResource::Sampler {
                _sampler: (**value).clone(),
            })),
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
    pub lifetime: BindGroupLifetime,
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
            lifetime: self.lifetime,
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
