use std::num::NonZeroU64;

use acacia_rhi::{
    AddressMode, BindingType, BufferBindingType, FilterMode, MipmapFilterMode, RhiError, RhiResult,
    SamplerBindingType, SamplerBorderColor, StorageTextureAccess, TextureSampleType,
};

use crate::formats::{texture_format, texture_view_dimension};

pub(crate) fn binding_type(value: BindingType) -> RhiResult<wgpu::BindingType> {
    Ok(match value {
        BindingType::Buffer {
            ty,
            has_dynamic_offset,
            min_binding_size,
        } => wgpu::BindingType::Buffer {
            ty: match ty {
                BufferBindingType::Uniform => wgpu::BufferBindingType::Uniform,
                BufferBindingType::Storage { read_only } => {
                    wgpu::BufferBindingType::Storage { read_only }
                }
            },
            has_dynamic_offset,
            min_binding_size: match min_binding_size {
                Some(0) => {
                    return Err(invalid(
                        "bind group layout",
                        "minimum buffer binding size is zero",
                    ));
                }
                Some(size) => NonZeroU64::new(size),
                None => None,
            },
        },
        BindingType::Sampler(value) => wgpu::BindingType::Sampler(match value {
            SamplerBindingType::Filtering => wgpu::SamplerBindingType::Filtering,
            SamplerBindingType::NonFiltering => wgpu::SamplerBindingType::NonFiltering,
            SamplerBindingType::Comparison => wgpu::SamplerBindingType::Comparison,
        }),
        BindingType::Texture {
            sample_type,
            view_dimension,
            multisampled,
        } => wgpu::BindingType::Texture {
            sample_type: match sample_type {
                TextureSampleType::Float { filterable } => {
                    wgpu::TextureSampleType::Float { filterable }
                }
                TextureSampleType::Depth => wgpu::TextureSampleType::Depth,
                TextureSampleType::Sint => wgpu::TextureSampleType::Sint,
                TextureSampleType::Uint => wgpu::TextureSampleType::Uint,
            },
            view_dimension: texture_view_dimension(view_dimension),
            multisampled,
        },
        BindingType::StorageTexture {
            access,
            format,
            view_dimension,
        } => wgpu::BindingType::StorageTexture {
            access: match access {
                StorageTextureAccess::WriteOnly => wgpu::StorageTextureAccess::WriteOnly,
                StorageTextureAccess::ReadOnly => wgpu::StorageTextureAccess::ReadOnly,
                StorageTextureAccess::ReadWrite => wgpu::StorageTextureAccess::ReadWrite,
                StorageTextureAccess::Atomic => wgpu::StorageTextureAccess::Atomic,
            },
            format: texture_format(format),
            view_dimension: texture_view_dimension(view_dimension),
        },
    })
}

pub(crate) fn address_mode(value: AddressMode) -> wgpu::AddressMode {
    match value {
        AddressMode::ClampToEdge => wgpu::AddressMode::ClampToEdge,
        AddressMode::Repeat => wgpu::AddressMode::Repeat,
        AddressMode::MirrorRepeat => wgpu::AddressMode::MirrorRepeat,
        AddressMode::ClampToBorder => wgpu::AddressMode::ClampToBorder,
    }
}

pub(crate) fn filter_mode(value: FilterMode) -> wgpu::FilterMode {
    match value {
        FilterMode::Nearest => wgpu::FilterMode::Nearest,
        FilterMode::Linear => wgpu::FilterMode::Linear,
    }
}

pub(crate) fn mipmap_filter_mode(value: MipmapFilterMode) -> wgpu::MipmapFilterMode {
    match value {
        MipmapFilterMode::Nearest => wgpu::MipmapFilterMode::Nearest,
        MipmapFilterMode::Linear => wgpu::MipmapFilterMode::Linear,
    }
}

pub(crate) fn border_color(value: SamplerBorderColor) -> wgpu::SamplerBorderColor {
    match value {
        SamplerBorderColor::TransparentBlack => wgpu::SamplerBorderColor::TransparentBlack,
        SamplerBorderColor::OpaqueBlack => wgpu::SamplerBorderColor::OpaqueBlack,
        SamplerBorderColor::OpaqueWhite => wgpu::SamplerBorderColor::OpaqueWhite,
        SamplerBorderColor::Zero => wgpu::SamplerBorderColor::Zero,
    }
}

fn invalid(object: &'static str, reason: impl Into<String>) -> RhiError {
    RhiError::InvalidDescriptor {
        object,
        reason: reason.into(),
    }
}
