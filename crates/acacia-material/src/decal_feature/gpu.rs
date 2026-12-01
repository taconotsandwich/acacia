use super::*;

pub(super) fn create_depth_bind_group_layout(
    device: &acacia_gpu::GpuDevice,
) -> Result<acacia_gpu::api::BindGroupLayout, acacia_gpu::GpuError> {
    device.create_bind_group_layout(
        &acacia_rhi::BindGroupLayoutDescriptor::new(vec![acacia_rhi::BindGroupLayoutEntry {
            binding: 0,
            visibility: acacia_rhi::ShaderStages::FRAGMENT,
            ty: acacia_rhi::BindingType::Texture {
                sample_type: acacia_rhi::TextureSampleType::Float { filterable: false },
                view_dimension: acacia_rhi::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }])
        .with_label("decal_depth"),
    )
}

pub(super) fn create_decal_bind_group_layout(
    device: &acacia_gpu::GpuDevice,
) -> Result<acacia_gpu::api::BindGroupLayout, acacia_gpu::GpuError> {
    device.create_bind_group_layout(
        &acacia_rhi::BindGroupLayoutDescriptor::new(vec![acacia_rhi::BindGroupLayoutEntry {
            binding: 0,
            visibility: acacia_rhi::ShaderStages::VERTEX | acacia_rhi::ShaderStages::FRAGMENT,
            ty: acacia_rhi::BindingType::Buffer {
                ty: acacia_rhi::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }])
        .with_label("decal_uniforms"),
    )
}

pub(super) fn create_decal_pipeline(
    device: &acacia_gpu::GpuDevice,
    shader_module: &acacia_gpu::api::ShaderModule,
    camera_layout: &acacia_gpu::api::BindGroupLayout,
    depth_layout: &acacia_gpu::api::BindGroupLayout,
    decal_layout: &acacia_gpu::api::BindGroupLayout,
    sample_count: u32,
    channels: DecalChannels,
) -> Result<acacia_gpu::api::RenderPipeline, acacia_gpu::GpuError> {
    let pipeline_layout = device.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
        label: Some("decal_projection_pipeline"),
        bind_group_layouts: &[Some(camera_layout), Some(depth_layout), Some(decal_layout)],
        immediate_size: 0,
    })?;

    device.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
        label: Some("decal_projection"),
        layout: Some(&pipeline_layout),
        vertex: acacia_gpu::api::VertexState {
            module: shader_module,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(acacia_gpu::api::FragmentState {
            module: shader_module,
            entry_point: Some("fs_main"),
            targets: &[
                Some(acacia_rhi::ColorTargetState {
                    format: acacia_rhi::TextureFormat::Rgba8Unorm,
                    blend: Some(acacia_rhi::BlendState::ALPHA_BLENDING),
                    // The color only: the surface's albedo alpha stays as it
                    // wrote it.
                    write_mask: if channels.contains(DecalChannels::ALBEDO) {
                        acacia_rhi::ColorWrites::COLOR
                    } else {
                        acacia_rhi::ColorWrites::empty()
                    },
                }),
                Some(acacia_rhi::ColorTargetState {
                    format: acacia_rhi::TextureFormat::Rgba16Float,
                    blend: Some(acacia_rhi::BlendState::ALPHA_BLENDING),
                    // The normal only: alpha holds the surface's occlusion,
                    // which the decal leaves as the surface wrote it.
                    write_mask: if channels.contains(DecalChannels::NORMAL) {
                        acacia_rhi::ColorWrites::COLOR
                    } else {
                        acacia_rhi::ColorWrites::empty()
                    },
                }),
                Some(acacia_rhi::ColorTargetState {
                    // Rg8Unorm: R=metallic, G=roughness. Alpha-blend (decal
                    // coverage in fragment .a) so decals modulate roughness by
                    // coverage like albedo/normal. GREEN keeps metallic intact.
                    format: acacia_rhi::TextureFormat::Rg8Unorm,
                    blend: Some(acacia_rhi::BlendState::ALPHA_BLENDING),
                    write_mask: if channels.contains(DecalChannels::ROUGHNESS) {
                        acacia_rhi::ColorWrites::GREEN
                    } else {
                        acacia_rhi::ColorWrites::empty()
                    },
                }),
                Some(acacia_rhi::ColorTargetState {
                    format: acacia_rhi::TextureFormat::R8Uint,
                    blend: None,
                    write_mask: if channels.contains(DecalChannels::NORMAL) {
                        acacia_rhi::ColorWrites::RED
                    } else {
                        acacia_rhi::ColorWrites::empty()
                    },
                }),
            ],
            compilation_options: Default::default(),
        }),
        primitive: acacia_rhi::PrimitiveState {
            topology: acacia_rhi::PrimitiveTopology::TriangleList,
            front_face: acacia_core::FrontFace::Ccw,
            cull_mode: Some(acacia_rhi::Face::Front),
            ..Default::default()
        },
        depth_stencil: None,
        multisample: acacia_rhi::MultisampleState {
            count: sample_count,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}
