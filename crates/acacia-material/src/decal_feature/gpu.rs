use super::*;

pub(super) fn create_depth_bind_group_layout(
    device: &acacia_gpu::GpuDevice,
) -> Result<acacia_gpu::api::BindGroupLayout, acacia_gpu::GpuError> {
    device.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
        label: Some("decal_depth"),
        entries: &[acacia_gpu::api::BindGroupLayoutEntry {
            binding: 0,
            visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
            ty: acacia_gpu::api::BindingType::Texture {
                sample_type: acacia_gpu::api::TextureSampleType::Float { filterable: false },
                view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    })
}

pub(super) fn create_decal_bind_group_layout(
    device: &acacia_gpu::GpuDevice,
) -> Result<acacia_gpu::api::BindGroupLayout, acacia_gpu::GpuError> {
    device.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
        label: Some("decal_uniforms"),
        entries: &[acacia_gpu::api::BindGroupLayoutEntry {
            binding: 0,
            visibility: acacia_gpu::api::ShaderStages::VERTEX
                | acacia_gpu::api::ShaderStages::FRAGMENT,
            ty: acacia_gpu::api::BindingType::Buffer {
                ty: acacia_gpu::api::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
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
    let pipeline_layout =
        device.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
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
                Some(acacia_gpu::api::ColorTargetState {
                    format: acacia_gpu::api::TextureFormat::Rgba8Unorm,
                    blend: Some(acacia_gpu::api::BlendState::ALPHA_BLENDING),
                    // The color only: the surface's albedo alpha stays as it
                    // wrote it.
                    write_mask: if channels.contains(DecalChannels::ALBEDO) {
                        acacia_gpu::api::ColorWrites::COLOR
                    } else {
                        acacia_gpu::api::ColorWrites::empty()
                    },
                }),
                Some(acacia_gpu::api::ColorTargetState {
                    format: acacia_gpu::api::TextureFormat::Rgba16Float,
                    blend: Some(acacia_gpu::api::BlendState::ALPHA_BLENDING),
                    // The normal only: alpha holds the surface's occlusion,
                    // which the decal leaves as the surface wrote it.
                    write_mask: if channels.contains(DecalChannels::NORMAL) {
                        acacia_gpu::api::ColorWrites::COLOR
                    } else {
                        acacia_gpu::api::ColorWrites::empty()
                    },
                }),
                Some(acacia_gpu::api::ColorTargetState {
                    // Rg8Unorm: R=metallic, G=roughness. Alpha-blend (decal
                    // coverage in fragment .a) so decals modulate roughness by
                    // coverage like albedo/normal. GREEN keeps metallic intact.
                    format: acacia_gpu::api::TextureFormat::Rg8Unorm,
                    blend: Some(acacia_gpu::api::BlendState::ALPHA_BLENDING),
                    write_mask: if channels.contains(DecalChannels::ROUGHNESS) {
                        acacia_gpu::api::ColorWrites::GREEN
                    } else {
                        acacia_gpu::api::ColorWrites::empty()
                    },
                }),
                Some(acacia_gpu::api::ColorTargetState {
                    format: acacia_gpu::api::TextureFormat::R8Uint,
                    blend: None,
                    write_mask: if channels.contains(DecalChannels::NORMAL) {
                        acacia_gpu::api::ColorWrites::RED
                    } else {
                        acacia_gpu::api::ColorWrites::empty()
                    },
                }),
            ],
            compilation_options: Default::default(),
        }),
        primitive: acacia_gpu::api::PrimitiveState {
            topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
            front_face: acacia_gpu::api::FrontFace::Ccw,
            cull_mode: Some(acacia_gpu::api::Face::Front),
            ..Default::default()
        },
        depth_stencil: None,
        multisample: acacia_gpu::api::MultisampleState {
            count: sample_count,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}
