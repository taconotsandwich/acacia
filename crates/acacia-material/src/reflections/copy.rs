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
        let layout = gpu.create_bind_group_layout(&api::BindGroupLayoutDescriptor {
            label: Some("reflection_array_copy"),
            entries: &[
                api::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: api::ShaderStages::COMPUTE,
                    ty: api::BindingType::Texture {
                        sample_type: api::TextureSampleType::Float { filterable: false },
                        view_dimension: api::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                api::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: api::ShaderStages::COMPUTE,
                    ty: api::BindingType::StorageTexture {
                        access: api::StorageTextureAccess::WriteOnly,
                        format: api::TextureFormat::Rgba16Float,
                        view_dimension: api::TextureViewDimension::D2Array,
                    },
                    count: None,
                },
                api::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: api::ShaderStages::COMPUTE,
                    ty: api::BindingType::Sampler(api::SamplerBindingType::NonFiltering),
                    count: None,
                },
                api::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: api::ShaderStages::COMPUTE,
                    ty: api::BindingType::Buffer {
                        ty: api::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        })?;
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
                usage: api::BufferUsages::UNIFORM,
            })
        };
        Ok(Self {
            layout,
            pipeline,
            sampler: gpu.create_sampler(&api::SamplerDescriptor {
                label: Some("reflection_copy_sampler"),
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
    ) -> Result<api::BindGroup, GpuError> {
        gpu.create_bind_group(&api::BindGroupDescriptor {
            label: Some("reflection_array_copy"),
            layout: &self.layout,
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
