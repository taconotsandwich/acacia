use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Buffer, BufferBindingType,
    BufferInitDescriptor, ColorTargetState, FilterMode, FragmentState, PipelineCompilationOptions,
    PipelineLayoutDescriptor, RenderPipeline, RenderPipelineDescriptor, Sampler,
    SamplerBindingType, SamplerDescriptor, ShaderModule, ShaderModuleDescriptor, TextureSampleType,
    TextureView, TextureViewDimension, VertexState,
};
use acacia_gpu::{
    BufferUsages, ColorWrites, GpuDevice, GpuError, MipmapFilterMode, MultisampleState,
    PrimitiveState, PrimitiveTopology, ShaderArtifactPackage, ShaderStages, TextureFormat,
};

pub(super) struct BloomShaderPackages {
    f16: Option<ShaderArtifactPackage>,
    f32: Option<ShaderArtifactPackage>,
}

impl BloomShaderPackages {
    pub(super) fn from_world(world: &World) -> Self {
        Self {
            f16: crate::shader_package::fixed(world, "bloom_f16"),
            f32: crate::shader_package::fixed(world, "bloom_f32"),
        }
    }

    pub(super) fn select(&self, supports_f16: bool) -> Option<&ShaderArtifactPackage> {
        if supports_f16 {
            self.f16.as_ref()
        } else {
            self.f32.as_ref()
        }
    }
}

pub(super) fn linear_sampler(gpu: &GpuDevice, label: &'static str) -> Result<Sampler, GpuError> {
    gpu.create_sampler(&SamplerDescriptor {
        label: Some(label),
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        mipmap_filter: MipmapFilterMode::Linear,
        ..Default::default()
    })
}

pub(super) fn uniform_buffer<T: bytemuck::Pod>(
    gpu: &GpuDevice,
    label: &'static str,
    value: &T,
) -> Result<Buffer, GpuError> {
    gpu.create_buffer_init(&BufferInitDescriptor {
        label: Some(label),
        contents: bytemuck::bytes_of(value),
        usage: BufferUsages::UNIFORM,
    })
}

fn texture_params_layout(
    gpu: &GpuDevice,
    label: &'static str,
    visibility: ShaderStages,
) -> Result<BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[
            BindGroupLayoutEntry {
                binding: 0,
                visibility,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: true },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 1,
                visibility,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: true },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 2,
                visibility,
                ty: BindingType::Sampler(SamplerBindingType::Filtering),
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 3,
                visibility,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

fn combine_layout(gpu: &GpuDevice, label: &'static str) -> Result<BindGroupLayout, GpuError> {
    texture_params_layout(gpu, label, ShaderStages::FRAGMENT)
}

pub(super) fn texture_params_bind_group(
    gpu: &GpuDevice,
    label: &'static str,
    layout: &BindGroupLayout,
    texture_view: &TextureView,
    sampler: &Sampler,
    params_buffer: &Buffer,
) -> Result<BindGroup, GpuError> {
    gpu.create_bind_group(&BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(texture_view),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::TextureView(texture_view),
            },
            BindGroupEntry {
                binding: 2,
                resource: BindingResource::Sampler(sampler),
            },
            BindGroupEntry {
                binding: 3,
                resource: params_buffer.as_entire_binding(),
            },
        ],
    })
}

pub(super) fn combine_bind_group(
    gpu: &GpuDevice,
    label: &'static str,
    layout: &BindGroupLayout,
    hdr_view: &TextureView,
    bloom_view: &TextureView,
    sampler: &Sampler,
    params_buffer: &Buffer,
) -> Result<BindGroup, GpuError> {
    gpu.create_bind_group(&BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(hdr_view),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::TextureView(bloom_view),
            },
            BindGroupEntry {
                binding: 2,
                resource: BindingResource::Sampler(sampler),
            },
            BindGroupEntry {
                binding: 3,
                resource: params_buffer.as_entire_binding(),
            },
        ],
    })
}

pub(super) struct BloomPipelines {
    pub(super) texture_params_layout: BindGroupLayout,
    pub(super) combine_layout: BindGroupLayout,
    pub(super) prefilter_pipeline: RenderPipeline,
    pub(super) blur_pipeline: RenderPipeline,
    pub(super) combine_pipeline: RenderPipeline,
}

impl BloomPipelines {
    pub(super) fn build(
        gpu: &GpuDevice,
        shader_package: &ShaderArtifactPackage,
        hdr_format: TextureFormat,
    ) -> Result<Self, GpuError> {
        let shader_module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("bloom_shader"),
            package: shader_package,
        })?;
        let texture_params_layout =
            texture_params_layout(gpu, "bloom_prefilter_bgl", ShaderStages::FRAGMENT)?;
        let combine_layout = combine_layout(gpu, "bloom_combine_bgl")?;
        let prefilter_pipeline = render_pipeline(
            gpu,
            &shader_module,
            "bloom_prefilter_pipeline",
            &texture_params_layout,
            hdr_format,
            "fs_prefilter",
        )?;
        let blur_pipeline = render_pipeline(
            gpu,
            &shader_module,
            "bloom_blur_pipeline",
            &texture_params_layout,
            hdr_format,
            "fs_blur",
        )?;
        let combine_pipeline = render_pipeline(
            gpu,
            &shader_module,
            "bloom_combine_pipeline",
            &combine_layout,
            hdr_format,
            "fs_combine",
        )?;
        Ok(Self {
            texture_params_layout,
            combine_layout,
            prefilter_pipeline,
            blur_pipeline,
            combine_pipeline,
        })
    }
}

fn render_pipeline(
    gpu: &GpuDevice,
    shader_module: &ShaderModule,
    label: &'static str,
    bind_group_layout: &BindGroupLayout,
    target_format: TextureFormat,
    fragment_entry: &'static str,
) -> Result<RenderPipeline, GpuError> {
    let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(bind_group_layout)],
        immediate_size: 0,
    })?;
    let targets = [Some(ColorTargetState {
        format: target_format,
        blend: None,
        write_mask: ColorWrites::ALL,
    })];
    gpu.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&pipeline_layout),
        vertex: VertexState {
            module: shader_module,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: PipelineCompilationOptions::default(),
        },
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: MultisampleState::default(),
        fragment: Some(FragmentState {
            module: shader_module,
            entry_point: Some(fragment_entry),
            targets: &targets,
            compilation_options: PipelineCompilationOptions::default(),
        }),
        multiview_mask: None,
        cache: None,
    })
}
