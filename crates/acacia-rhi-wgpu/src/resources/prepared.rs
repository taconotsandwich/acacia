use std::num::NonZeroU64;

use acacia_rhi::{
    BindingType, BufferBindingType, DescriptorValidationError, GraphicsCapabilities, RhiError, RhiResult,
    validation::DynamicBinding,
};

use crate::device::{NativeBuffer, NativeSampler, NativeTextureView};

pub(super) struct PreparedBuffer {
    pub(super) handle: acacia_rhi::BufferHandle,
    pub(super) buffer: NativeBuffer,
    pub(super) offset: u64,
    pub(super) size: Option<NonZeroU64>,
    pub(super) effective_size: u64,
}

pub(super) enum PreparedResource {
    Buffer(PreparedBuffer),
    BufferArray(Vec<PreparedBuffer>),
    Sampler(NativeSampler),
    SamplerArray(Vec<NativeSampler>),
    TextureView(NativeTextureView),
    TextureViewArray(Vec<NativeTextureView>),
}

impl PreparedResource {
    pub(super) fn buffer_handles(&self) -> Vec<acacia_rhi::BufferHandle> {
        match self {
            Self::Buffer(value) => vec![value.handle],
            Self::BufferArray(values) => values.iter().map(|value| value.handle).collect(),
            _ => Vec::new(),
        }
    }

    pub(super) fn buffer_sizes(&self) -> Option<Vec<u64>> {
        match self {
            Self::Buffer(value) => Some(vec![value.effective_size]),
            Self::BufferArray(values) => Some(values.iter().map(|value| value.effective_size).collect()),
            _ => None,
        }
    }

    pub(super) fn dynamic_binding(
        &self,
        layout: &acacia_rhi::BindGroupLayoutEntry,
        capabilities: &GraphicsCapabilities,
    ) -> RhiResult<DynamicBinding> {
        let Self::Buffer(value) = self else {
            return Err(invalid(
                "bind group",
                DescriptorValidationError::DynamicBufferBindingMustBeSingular {
                    binding: layout.binding,
                },
            ));
        };
        let BindingType::Buffer { ty, .. } = layout.ty else {
            return Err(invalid(
                "bind group",
                DescriptorValidationError::BindGroupResourceKindMismatch {
                    binding: layout.binding,
                },
            ));
        };
        let alignment = match ty {
            BufferBindingType::Uniform => u64::from(capabilities.limits.min_uniform_buffer_offset_alignment),
            BufferBindingType::Storage { .. } => u64::from(capabilities.limits.min_storage_buffer_offset_alignment),
        };
        Ok(DynamicBinding {
            binding: layout.binding,
            base_offset: value.offset,
            binding_size: value.effective_size,
            buffer_size: value.buffer.descriptor.size,
            alignment,
        })
    }

    pub(super) fn buffer_array(&self) -> Option<Vec<wgpu::BufferBinding<'_>>> {
        let Self::BufferArray(values) = self else {
            return None;
        };
        Some(values.iter().map(PreparedBuffer::binding).collect())
    }

    pub(super) fn sampler_array(&self) -> Option<Vec<&wgpu::Sampler>> {
        let Self::SamplerArray(values) = self else {
            return None;
        };
        Some(values.iter().map(|value| &value.value).collect())
    }

    pub(super) fn view_array(&self) -> Option<Vec<&wgpu::TextureView>> {
        let Self::TextureViewArray(values) = self else {
            return None;
        };
        Some(values.iter().map(|value| &value.value).collect())
    }

    pub(super) fn as_binding_resource<'a>(
        &'a self,
        buffers: Option<&'a [wgpu::BufferBinding<'a>]>,
        samplers: Option<&'a [&'a wgpu::Sampler]>,
        views: Option<&'a [&'a wgpu::TextureView]>,
    ) -> RhiResult<wgpu::BindingResource<'a>> {
        Ok(match self {
            Self::Buffer(value) => wgpu::BindingResource::Buffer(value.binding()),
            Self::BufferArray(_) => wgpu::BindingResource::BufferArray(buffers.ok_or(invalid(
                "bind group",
                DescriptorValidationError::UnpreparedBindingArray { kind: "buffer" },
            ))?),
            Self::Sampler(value) => wgpu::BindingResource::Sampler(&value.value),
            Self::SamplerArray(_) => wgpu::BindingResource::SamplerArray(samplers.ok_or(invalid(
                "bind group",
                DescriptorValidationError::UnpreparedBindingArray { kind: "sampler" },
            ))?),
            Self::TextureView(value) => wgpu::BindingResource::TextureView(&value.value),
            Self::TextureViewArray(_) => wgpu::BindingResource::TextureViewArray(views.ok_or(invalid(
                "bind group",
                DescriptorValidationError::UnpreparedBindingArray { kind: "texture" },
            ))?),
        })
    }
}

impl PreparedBuffer {
    fn binding(&self) -> wgpu::BufferBinding<'_> {
        wgpu::BufferBinding {
            buffer: &self.buffer.value,
            offset: self.offset,
            size: self.size,
        }
    }
}

pub(super) fn invalid(object: &'static str, reason: DescriptorValidationError) -> RhiError {
    RhiError::InvalidDescriptor { object, reason }
}
