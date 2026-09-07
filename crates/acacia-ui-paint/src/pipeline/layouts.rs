//! The bind group layouts the UI pipelines are built over.
//!
//! Every one of them is described once here rather than beside the pipeline
//! that uses it, because the groups themselves are built somewhere else
//! entirely -- in `gpu_buffers`, against buffers that outlive any one pipeline
//! -- and the two halves have to agree exactly.

use acacia_gpu::{GpuDevice, GpuError};

/// One view matrix, and the instances a batch of one kind expands.
pub(super) fn view_bg_layout(
    gpu: &GpuDevice,
) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
        label: Some("ui_view_bg"),
        entries: &[
            acacia_gpu::api::BindGroupLayoutEntry {
                binding: 0,
                visibility: acacia_gpu::api::ShaderStages::VERTEX,
                ty: acacia_gpu::api::BindingType::Buffer {
                    ty: acacia_gpu::api::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: acacia_gpu::api::BufferSize::new(super::VIEW_MATRIX_SIZE),
                },
                count: None,
            },
            acacia_gpu::api::BindGroupLayoutEntry {
                binding: 1,
                visibility: acacia_gpu::api::ShaderStages::VERTEX
                    | acacia_gpu::api::ShaderStages::FRAGMENT,
                ty: acacia_gpu::api::BindingType::Buffer {
                    ty: acacia_gpu::api::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

/// A sampled texture and the sampler that reads it: the glyph atlas, or one
/// image.
pub(super) fn text_bg_layout(
    gpu: &GpuDevice,
) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
        label: Some("ui_text_bg"),
        entries: &[
            acacia_gpu::api::BindGroupLayoutEntry {
                binding: 0,
                visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                ty: acacia_gpu::api::BindingType::Texture {
                    sample_type: acacia_gpu::api::TextureSampleType::Float { filterable: true },
                    view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            acacia_gpu::api::BindGroupLayoutEntry {
                binding: 1,
                visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                ty: acacia_gpu::api::BindingType::Sampler(
                    acacia_gpu::api::SamplerBindingType::Filtering,
                ),
                count: None,
            },
        ],
    })
}

/// The uniform, the surface and its sampler, and the mask that covers it.
pub(super) fn composite_bg_layout(
    gpu: &GpuDevice,
) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
        label: Some("ui_composite_bg"),
        entries: &[
            acacia_gpu::api::BindGroupLayoutEntry {
                binding: 0,
                visibility: acacia_gpu::api::ShaderStages::VERTEX
                    .union(acacia_gpu::api::ShaderStages::FRAGMENT),
                ty: acacia_gpu::api::BindingType::Buffer {
                    ty: acacia_gpu::api::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: acacia_gpu::api::BufferSize::new(
                        super::COMPOSITE_UNIFORM_SIZE,
                    ),
                },
                count: None,
            },
            acacia_gpu::api::BindGroupLayoutEntry {
                binding: 1,
                visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                ty: acacia_gpu::api::BindingType::Texture {
                    sample_type: acacia_gpu::api::TextureSampleType::Float { filterable: true },
                    view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            acacia_gpu::api::BindGroupLayoutEntry {
                binding: 2,
                visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                ty: acacia_gpu::api::BindingType::Sampler(
                    acacia_gpu::api::SamplerBindingType::Filtering,
                ),
                count: None,
            },
            acacia_gpu::api::BindGroupLayoutEntry {
                binding: 3,
                visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                ty: acacia_gpu::api::BindingType::Texture {
                    sample_type: acacia_gpu::api::TextureSampleType::Float { filterable: true },
                    view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    })
}

/// The view a shape is projected through, and the shape itself. Both are
/// dynamic: one group serves every shape of the frame under every canvas that
/// draws one.
pub(super) fn clip_mask_bg_layout(
    gpu: &GpuDevice,
) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
        label: Some("ui_clip_mask_bg"),
        entries: &[
            acacia_gpu::api::BindGroupLayoutEntry {
                binding: 2,
                visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                ty: acacia_gpu::api::BindingType::Buffer {
                    ty: acacia_gpu::api::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: acacia_gpu::api::BufferSize::new(8),
                },
                count: None,
            },
            acacia_gpu::api::BindGroupLayoutEntry {
                binding: 0,
                visibility: acacia_gpu::api::ShaderStages::VERTEX,
                ty: acacia_gpu::api::BindingType::Buffer {
                    ty: acacia_gpu::api::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: acacia_gpu::api::BufferSize::new(super::VIEW_MATRIX_SIZE),
                },
                count: None,
            },
            acacia_gpu::api::BindGroupLayoutEntry {
                binding: 1,
                visibility: acacia_gpu::api::ShaderStages::VERTEX
                    .union(acacia_gpu::api::ShaderStages::FRAGMENT),
                ty: acacia_gpu::api::BindingType::Buffer {
                    ty: acacia_gpu::api::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: acacia_gpu::api::BufferSize::new(
                        super::CLIP_MASK_UNIFORM_SIZE,
                    ),
                },
                count: None,
            },
        ],
    })
}
