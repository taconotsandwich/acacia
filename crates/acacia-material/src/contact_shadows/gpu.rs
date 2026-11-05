use acacia_ecs::World;
use acacia_gpu::{BindGroupLayoutHandle, GpuDeviceId, GpuError, api};
use acacia_render::RenderResources;
use acacia_shader::ShaderVariantCache;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct PipelineKey {
    pub device: GpuDeviceId,
    pub layouts: [BindGroupLayoutHandle; 2],
}

pub(super) struct ContactPipeline {
    pub key: PipelineKey,
    pub layout: api::BindGroupLayout,
    pub pipeline: api::ComputePipeline,
}

impl ContactPipeline {
    pub fn build(
        world: &World,
        res: &RenderResources<'_>,
        key: PipelineKey,
    ) -> Result<Self, GpuError> {
        let cache = world
            .get_resource::<ShaderVariantCache>()
            .ok_or_else(|| GpuError::Command("contact shadows shader cache missing".into()))?;
        let package = crate::shader_package::fixed(cache.library(), "contact_shadows")
            .map_err(|error| GpuError::Command(error.to_string()))?;
        let shader = res.gpu.create_shader_module(&api::ShaderModuleDescriptor {
            label: Some("contact_shadows"),
            package: &package,
        })?;
        let entry = |binding, ty| api::BindGroupLayoutEntry {
            binding,
            visibility: api::ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let sampled = api::BindingType::Texture {
            sample_type: api::TextureSampleType::Float { filterable: false },
            view_dimension: api::TextureViewDimension::D2,
            multisampled: false,
        };
        let layout = res
            .gpu
            .create_bind_group_layout(&api::BindGroupLayoutDescriptor {
                label: Some("contact_shadows"),
                entries: &[
                    entry(0, sampled),
                    entry(
                        1,
                        api::BindingType::Texture {
                            sample_type: api::TextureSampleType::Uint,
                            view_dimension: api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                    ),
                    entry(
                        2,
                        api::BindingType::StorageTexture {
                            access: api::StorageTextureAccess::WriteOnly,
                            format: api::TextureFormat::Rg32Uint,
                            view_dimension: api::TextureViewDimension::D2,
                        },
                    ),
                    entry(
                        3,
                        api::BindingType::Buffer {
                            ty: api::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                    ),
                ],
            })?;
        let pipeline_layout = res
            .gpu
            .create_pipeline_layout(&api::PipelineLayoutDescriptor {
                label: Some("contact_shadows"),
                bind_group_layouts: &[
                    Some(res.bind_groups.get_layout(key.layouts[0])?),
                    Some(res.bind_groups.get_layout(key.layouts[1])?),
                    Some(&layout),
                ],
                immediate_size: 0,
            })?;
        let pipeline = res
            .gpu
            .create_compute_pipeline(&api::ComputePipelineDescriptor {
                label: Some("contact_shadows"),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some("cs_main"),
                compilation_options: Default::default(),
                cache: None,
            })?;
        Ok(Self {
            key,
            layout,
            pipeline,
        })
    }
}
