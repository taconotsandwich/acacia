use acacia_gpu::GpuDevice;
use acacia_shader::{ShaderError, ShaderLibrary};

use super::SCENE_COLOR_FORMAT;

pub(super) struct SceneColorPipelines {
    pub(super) build_bg_layout: acacia_gpu::api::BindGroupLayout,
    pub(super) copy_pipeline: acacia_gpu::api::ComputePipeline,
    pub(super) down_pipeline: acacia_gpu::api::ComputePipeline,
}

impl SceneColorPipelines {
    pub(super) fn new(gpu: &GpuDevice, shaders: &ShaderLibrary) -> Result<Self, ShaderError> {
        let device = gpu;
        let build_bg_layout =
            device.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some("scene_color_build_bgl"),
                entries: &[
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: acacia_gpu::api::ShaderStages::COMPUTE,
                        ty: acacia_gpu::api::BindingType::Texture {
                            sample_type: acacia_gpu::api::TextureSampleType::Float {
                                filterable: false,
                            },
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    acacia_gpu::api::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: acacia_gpu::api::ShaderStages::COMPUTE,
                        ty: acacia_gpu::api::BindingType::StorageTexture {
                            access: acacia_gpu::api::StorageTextureAccess::WriteOnly,
                            format: SCENE_COLOR_FORMAT,
                            view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                        },
                        count: None,
                    },
                ],
            })?;

        let pipeline_layout =
            device.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
                label: Some("scene_color_build_layout"),
                bind_group_layouts: &[Some(&build_bg_layout)],
                immediate_size: 0,
            })?;
        let shader_package = crate::shader_package::fixed(shaders, "scene_color")?;
        let shader_module =
            device.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                label: Some("scene_color_build_shader"),
                package: &shader_package,
            })?;
        let copy_pipeline =
            device.create_compute_pipeline(&acacia_gpu::api::ComputePipelineDescriptor {
                label: Some("scene_color_copy"),
                layout: Some(&pipeline_layout),
                module: &shader_module,
                entry_point: Some("cs_copy"),
                compilation_options: Default::default(),
                cache: None,
            })?;
        let down_pipeline =
            device.create_compute_pipeline(&acacia_gpu::api::ComputePipelineDescriptor {
                label: Some("scene_color_down"),
                layout: Some(&pipeline_layout),
                module: &shader_module,
                entry_point: Some("cs_down"),
                compilation_options: Default::default(),
                cache: None,
            })?;

        Ok(Self {
            build_bg_layout,
            copy_pipeline,
            down_pipeline,
        })
    }
}
