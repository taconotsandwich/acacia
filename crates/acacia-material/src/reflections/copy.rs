use acacia_gpu::{GpuDevice, GpuError, api};
use acacia_shader::{ShaderError, ShaderLibrary};

/// The one reflection image-copy pipeline, shared by face capture and atlas copies.
pub(crate) struct ReflectionCopy {
    layout: api::BindGroupLayout,
    pub pipeline: api::ComputePipeline,
    sampler: api::Sampler,
    parameters: [api::Buffer; 2],
}

impl ReflectionCopy {
    pub fn new(gpu: &GpuDevice, shaders: &ShaderLibrary) -> Result<Self, ShaderError> {
        let layout = gpu.create_bind_group_layout(
            &acacia_rhi::BindGroupLayoutDescriptor::new(vec![
                acacia_rhi::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: acacia_rhi::ShaderStages::COMPUTE,
                    ty: acacia_rhi::BindingType::Texture {
                        sample_type: acacia_rhi::TextureSampleType::Float { filterable: false },
                        view_dimension: acacia_rhi::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                acacia_rhi::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: acacia_rhi::ShaderStages::COMPUTE,
                    ty: acacia_rhi::BindingType::StorageTexture {
                        access: acacia_rhi::StorageTextureAccess::WriteOnly,
                        format: acacia_rhi::TextureFormat::Rgba16Float,
                        view_dimension: acacia_rhi::TextureViewDimension::D2Array,
                    },
                    count: None,
                },
                acacia_rhi::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: acacia_rhi::ShaderStages::COMPUTE,
                    ty: acacia_rhi::BindingType::Sampler(acacia_rhi::SamplerBindingType::NonFiltering),
                    count: None,
                },
                acacia_rhi::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: acacia_rhi::ShaderStages::COMPUTE,
                    ty: acacia_rhi::BindingType::Buffer {
                        ty: acacia_rhi::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ])
            .with_label("reflection_array_copy"),
        )?;
        let pipeline_layout = gpu.create_pipeline_layout(&api::PipelineLayoutDescriptor {
            label: Some("reflection_array_copy"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        })?;
        let package = crate::shader_package::fixed(shaders, "reflection_array_copy")?;
        let module = gpu.create_shader_module(&api::ShaderModuleDescriptor {
            label: Some("reflection_array_copy"),
            package: &package,
        })?;
        let pipeline = gpu.create_compute_pipeline(&api::ComputePipelineDescriptor {
            label: Some("reflection_array_copy"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        })?;
        let parameter = |mirror: u32| {
            gpu.create_buffer_init(&api::BufferInitDescriptor {
                label: Some("reflection_copy_orientation"),
                contents: bytemuck::cast_slice(&[mirror, 0, 0, 0]),
                usage: acacia_rhi::BufferUsages::UNIFORM,
            })
        };
        Ok(Self {
            layout,
            pipeline,
            sampler: gpu.create_sampler(&acacia_rhi::SamplerDescriptor {
                label: Some("reflection_copy_sampler".into()),
                mag_filter: acacia_core::FilterMode::Nearest,
                min_filter: acacia_core::FilterMode::Nearest,
                mipmap_filter: acacia_core::FilterMode::Nearest,
                ..Default::default()
            })?,
            parameters: [parameter(0)?, parameter(1)?],
        })
    }

    pub fn group(
        &self,
        gpu: &GpuDevice,
        source: &api::TextureView,
        destination: &api::TextureView,
        mirror: bool,
        lifetime: acacia_rhi::BindGroupLifetime,
    ) -> Result<api::BindGroup, GpuError> {
        gpu.create_bind_group(&api::BindGroupDescriptor {
            label: Some("reflection_array_copy"),
            layout: &self.layout,
            lifetime,
            entries: &[
                api::BindGroupEntry {
                    binding: 0,
                    resource: api::BindingResource::TextureView(source),
                },
                api::BindGroupEntry {
                    binding: 1,
                    resource: api::BindingResource::TextureView(destination),
                },
                api::BindGroupEntry {
                    binding: 2,
                    resource: api::BindingResource::Sampler(&self.sampler),
                },
                api::BindGroupEntry {
                    binding: 3,
                    resource: self.parameters[usize::from(mirror)].as_entire_binding(),
                },
            ],
        })
    }
}
