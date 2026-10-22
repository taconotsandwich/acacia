use acacia_gpu::api::{BindGroupLayout, TextureFormat};

pub(super) struct LightDrawResources2D {
    pub(super) sprite_bind_group: acacia_gpu::api::BindGroup,
    pub(super) view_bind_group: acacia_gpu::api::BindGroup,
    pub(super) pipeline: acacia_gpu::api::RenderPipeline,
}

#[derive(Clone)]
struct StaticLightResources {
    sampler: acacia_gpu::api::Sampler,
    sprite_layout: BindGroupLayout,
    view_layout: BindGroupLayout,
    pipeline: acacia_gpu::api::RenderPipeline,
}

#[derive(PartialEq, Eq)]
struct PipelineKey {
    package: [u8; 32],
    light_layout: BindGroupLayout,
    format: TextureFormat,
    blend: bool,
}

#[derive(Default)]
pub(super) struct LightPipelineCache {
    entries: Vec<(PipelineKey, StaticLightResources)>,
}

impl LightPipelineCache {
    fn pipeline(
        &mut self,
        gpu: &acacia_gpu::GpuDevice,
        package: &acacia_gpu::ShaderArtifactPackage,
        light_layout: &BindGroupLayout,
        background: Option<acacia_gpu::api::Color>,
        format: TextureFormat,
    ) -> Result<StaticLightResources, acacia_gpu::GpuError> {
        let key = PipelineKey {
            package: package.artifacts()[0].package_digest,
            light_layout: light_layout.clone(),
            format,
            blend: background.is_none(),
        };
        if let Some((_, resources)) = self.entries.iter().find(|(existing, _)| *existing == key) {
            return Ok(resources.clone());
        }
        let resources = create_static_resources(gpu, package, light_layout, background, format)?;
        // Keep a small set of output variants without retaining every shader
        // package or light-layout replacement from a long editing session.
        if self.entries.len() == 8 {
            self.entries.remove(0);
        }
        self.entries.push((key, resources.clone()));
        Ok(resources)
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_draw_resources(
    gpu: &acacia_gpu::GpuDevice,
    shader_package: &acacia_gpu::ShaderArtifactPackage,
    light_layout: &acacia_gpu::api::BindGroupLayout,
    color_view: &acacia_gpu::api::TextureView,
    normal_view: &acacia_gpu::api::TextureView,
    shadow_view: &acacia_gpu::api::TextureView,
    camera: [f32; 4],
    background: Option<acacia_gpu::api::Color>,
    format: acacia_gpu::api::TextureFormat,
    cache: &mut LightPipelineCache,
) -> Result<LightDrawResources2D, acacia_gpu::GpuError> {
    let resources = cache.pipeline(gpu, shader_package, light_layout, background, format)?;
    let sprite_bind_group = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
        label: Some("light2d_sprite_bg"),
        layout: &resources.sprite_layout,
        entries: &[
            acacia_gpu::api::BindGroupEntry {
                binding: 0,
                resource: acacia_gpu::api::BindingResource::TextureView(color_view),
            },
            acacia_gpu::api::BindGroupEntry {
                binding: 1,
                resource: acacia_gpu::api::BindingResource::Sampler(&resources.sampler),
            },
            acacia_gpu::api::BindGroupEntry {
                binding: 2,
                resource: acacia_gpu::api::BindingResource::TextureView(normal_view),
            },
            acacia_gpu::api::BindGroupEntry {
                binding: 3,
                resource: acacia_gpu::api::BindingResource::TextureView(shadow_view),
            },
        ],
    })?;
    let view_buffer = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
        label: Some("light2d_view_uniform_buf"),
        contents: bytemuck::bytes_of(&[
            camera,
            background.map_or([0.0; 4], |color| {
                [
                    color.r as f32,
                    color.g as f32,
                    color.b as f32,
                    color.a as f32,
                ]
            }),
        ]),
        usage: acacia_gpu::api::BufferUsages::UNIFORM,
    })?;
    let view_bind_group = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
        label: Some("light2d_view_uniform_bg"),
        layout: &resources.view_layout,
        entries: &[acacia_gpu::api::BindGroupEntry {
            binding: 0,
            resource: view_buffer.as_entire_binding(),
        }],
    })?;
    Ok(LightDrawResources2D {
        sprite_bind_group,
        view_bind_group,
        pipeline: resources.pipeline,
    })
}

fn create_static_resources(
    gpu: &acacia_gpu::GpuDevice,
    shader_package: &acacia_gpu::ShaderArtifactPackage,
    light_layout: &BindGroupLayout,
    background: Option<acacia_gpu::api::Color>,
    format: TextureFormat,
) -> Result<StaticLightResources, acacia_gpu::GpuError> {
    let sampler = gpu.create_sampler(&acacia_gpu::api::SamplerDescriptor {
        label: Some("light2d_sprite_sampler"),
        mag_filter: acacia_gpu::api::FilterMode::Nearest,
        min_filter: acacia_gpu::api::FilterMode::Nearest,
        ..Default::default()
    })?;
    let sprite_layout =
        gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
            label: Some("light2d_sprite_bgl"),
            entries: &[
                texture_layout_entry(0, true),
                acacia_gpu::api::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                    ty: acacia_gpu::api::BindingType::Sampler(
                        acacia_gpu::api::SamplerBindingType::Filtering,
                    ),
                    count: None,
                },
                texture_layout_entry(2, true),
                texture_layout_entry(3, false),
            ],
        })?;
    let view_layout =
        gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
            label: Some("light2d_view_uniform_bgl"),
            entries: &[acacia_gpu::api::BindGroupLayoutEntry {
                binding: 0,
                visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                ty: acacia_gpu::api::BindingType::Buffer {
                    ty: acacia_gpu::api::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        })?;
    let layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
        label: Some("light2d_pipeline_layout"),
        bind_group_layouts: &[Some(&sprite_layout), Some(light_layout), Some(&view_layout)],
        immediate_size: 0,
    })?;
    let shader = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
        label: Some("light2d_shader"),
        package: shader_package,
    })?;
    let pipeline = gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
        label: Some("light2d_pipeline"),
        layout: Some(&layout),
        vertex: acacia_gpu::api::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        primitive: acacia_gpu::api::PrimitiveState {
            topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: acacia_gpu::api::MultisampleState::default(),
        fragment: Some(acacia_gpu::api::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(acacia_gpu::api::ColorTargetState {
                format,
                // A clearing camera replaces its view with the lit sprites
                // over its unlit background. A loading camera composites
                // only its sprites over the previous output.
                blend: background
                    .is_none()
                    .then_some(acacia_gpu::api::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: acacia_gpu::api::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        multiview_mask: None,
        cache: None,
    })?;
    Ok(StaticLightResources {
        sampler,
        sprite_layout,
        view_layout,
        pipeline,
    })
}

fn texture_layout_entry(binding: u32, filterable: bool) -> acacia_gpu::api::BindGroupLayoutEntry {
    acacia_gpu::api::BindGroupLayoutEntry {
        binding,
        visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
        ty: acacia_gpu::api::BindingType::Texture {
            sample_type: acacia_gpu::api::TextureSampleType::Float { filterable },
            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}
