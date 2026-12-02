//! The bind group layouts the UI pipelines are built over.
//!
//! Every one of them is described once here rather than beside the pipeline
//! that uses it, because the groups themselves are built somewhere else
//! entirely -- in `gpu_buffers`, against buffers that outlive any one pipeline
//! -- and the two halves have to agree exactly.

use acacia_gpu::{GpuDevice, GpuError};

/// One view matrix, and the instances a batch of one kind expands.
pub(super) fn view_bg_layout(gpu: &GpuDevice) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(
        &acacia_rhi::BindGroupLayoutDescriptor::new(vec![
            acacia_rhi::BindGroupLayoutEntry {
                binding: 0,
                visibility: acacia_rhi::ShaderStages::VERTEX,
                ty: acacia_rhi::BindingType::Buffer {
                    ty: acacia_rhi::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: {
                        let size = super::VIEW_MATRIX_SIZE;
                        (size > 0).then_some(size)
                    },
                },
                count: None,
            },
            acacia_rhi::BindGroupLayoutEntry {
                binding: 1,
                visibility: acacia_rhi::ShaderStages::VERTEX | acacia_rhi::ShaderStages::FRAGMENT,
                ty: acacia_rhi::BindingType::Buffer {
                    ty: acacia_rhi::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ])
        .with_label("ui_view_bg"),
    )
}

/// A sampled texture and the sampler that reads it: the glyph atlas, or one
/// image.
pub(super) fn text_bg_layout(gpu: &GpuDevice) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(
        &acacia_rhi::BindGroupLayoutDescriptor::new(vec![
            acacia_rhi::BindGroupLayoutEntry {
                binding: 0,
                visibility: acacia_rhi::ShaderStages::FRAGMENT,
                ty: acacia_rhi::BindingType::Texture {
                    sample_type: acacia_rhi::TextureSampleType::Float { filterable: true },
                    view_dimension: acacia_rhi::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            acacia_rhi::BindGroupLayoutEntry {
                binding: 1,
                visibility: acacia_rhi::ShaderStages::FRAGMENT,
                ty: acacia_rhi::BindingType::Sampler(acacia_rhi::SamplerBindingType::Filtering),
                count: None,
            },
        ])
        .with_label("ui_text_bg"),
    )
}

/// The GPU gradient colour-stop storage buffer read by analytic gradients.
pub(super) fn gradient_stops_bg_layout(gpu: &GpuDevice) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(
        &acacia_rhi::BindGroupLayoutDescriptor::new(vec![acacia_rhi::BindGroupLayoutEntry {
            binding: 0,
            visibility: acacia_rhi::ShaderStages::FRAGMENT,
            ty: acacia_rhi::BindingType::Buffer {
                ty: acacia_rhi::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: {
                    let size = super::GRADIENT_STOP_SIZE;
                    (size > 0).then_some(size)
                },
            },
            count: None,
        }])
        .with_label("ui_gradient_stops_bg"),
    )
}

/// The uniform, the surface and its sampler, the mask or backdrop, and the
/// gradient-stop storage buffer for analytic gradient masks.
pub(super) fn composite_bg_layout(gpu: &GpuDevice) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(
        &acacia_rhi::BindGroupLayoutDescriptor::new(vec![
            acacia_rhi::BindGroupLayoutEntry {
                binding: 0,
                visibility: acacia_rhi::ShaderStages::VERTEX.union(acacia_rhi::ShaderStages::FRAGMENT),
                ty: acacia_rhi::BindingType::Buffer {
                    ty: acacia_rhi::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: {
                        let size = super::COMPOSITE_UNIFORM_SIZE;
                        (size > 0).then_some(size)
                    },
                },
                count: None,
            },
            acacia_rhi::BindGroupLayoutEntry {
                binding: 1,
                visibility: acacia_rhi::ShaderStages::FRAGMENT,
                ty: acacia_rhi::BindingType::Texture {
                    sample_type: acacia_rhi::TextureSampleType::Float { filterable: true },
                    view_dimension: acacia_rhi::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            acacia_rhi::BindGroupLayoutEntry {
                binding: 2,
                visibility: acacia_rhi::ShaderStages::FRAGMENT,
                ty: acacia_rhi::BindingType::Sampler(acacia_rhi::SamplerBindingType::Filtering),
                count: None,
            },
            acacia_rhi::BindGroupLayoutEntry {
                binding: 3,
                visibility: acacia_rhi::ShaderStages::FRAGMENT,
                ty: acacia_rhi::BindingType::Texture {
                    sample_type: acacia_rhi::TextureSampleType::Float { filterable: true },
                    view_dimension: acacia_rhi::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            acacia_rhi::BindGroupLayoutEntry {
                binding: 4,
                visibility: acacia_rhi::ShaderStages::FRAGMENT,
                ty: acacia_rhi::BindingType::Buffer {
                    ty: acacia_rhi::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: {
                        let size = super::GRADIENT_STOP_SIZE;
                        (size > 0).then_some(size)
                    },
                },
                count: None,
            },
        ])
        .with_label("ui_composite_bg"),
    )
}

/// The view a shape is projected through, and the shape itself. Both are
/// dynamic: one group serves every shape of the frame under every canvas that
/// draws one.
pub(super) fn clip_mask_bg_layout(gpu: &GpuDevice) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(
        &acacia_rhi::BindGroupLayoutDescriptor::new(vec![
            acacia_rhi::BindGroupLayoutEntry {
                binding: 2,
                visibility: acacia_rhi::ShaderStages::FRAGMENT,
                ty: acacia_rhi::BindingType::Buffer {
                    ty: acacia_rhi::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: Some(8),
                },
                count: None,
            },
            acacia_rhi::BindGroupLayoutEntry {
                binding: 0,
                visibility: acacia_rhi::ShaderStages::VERTEX,
                ty: acacia_rhi::BindingType::Buffer {
                    ty: acacia_rhi::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: {
                        let size = super::VIEW_MATRIX_SIZE;
                        (size > 0).then_some(size)
                    },
                },
                count: None,
            },
            acacia_rhi::BindGroupLayoutEntry {
                binding: 1,
                visibility: acacia_rhi::ShaderStages::VERTEX.union(acacia_rhi::ShaderStages::FRAGMENT),
                ty: acacia_rhi::BindingType::Buffer {
                    ty: acacia_rhi::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: {
                        let size = super::CLIP_MASK_UNIFORM_SIZE;
                        (size > 0).then_some(size)
                    },
                },
                count: None,
            },
        ])
        .with_label("ui_clip_mask_bg"),
    )
}
