use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroup, BindGroupLayout, Buffer, RenderPipeline, Sampler, ShaderModule, ShaderModuleDescriptor, TextureView,
};
use acacia_gpu::{GpuDevice, GpuError, api::ShaderArtifactPackage};
use acacia_rhi::TextureFormat;
use acacia_rhi::TextureSampleType;

use crate::fullscreen::{
    SingleFullscreenPipelineDesc, create_single_layout_fullscreen_pipeline, two_texture_params_bind_group,
    two_texture_params_layout,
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

pub(super) fn texture_params_bind_group(
    gpu: &GpuDevice,
    label: &'static str,
    layout: &BindGroupLayout,
    texture_view: &TextureView,
    sampler: &Sampler,
    params_buffer: &Buffer,
) -> Result<BindGroup, GpuError> {
    two_texture_params_bind_group(gpu, label, layout, texture_view, texture_view, sampler, params_buffer)
}

pub(super) struct BloomPipelines {
    pub(super) texture_params_layout: BindGroupLayout,
    pub(super) combine_layout: BindGroupLayout,
    pub(super) prefilter_pipeline: RenderPipeline,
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
        let filterable = TextureSampleType::Float { filterable: true };
        let texture_params_layout = two_texture_params_layout(gpu, "bloom_prefilter_bgl", filterable, filterable)?;
        let combine_layout = two_texture_params_layout(gpu, "bloom_combine_bgl", filterable, filterable)?;
        let prefilter_pipeline = render_pipeline(
            gpu,
            &shader_module,
            "bloom_prefilter_pipeline",
            &texture_params_layout,
            hdr_format,
            "fs_prefilter",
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
    create_single_layout_fullscreen_pipeline(
        gpu,
        SingleFullscreenPipelineDesc {
            label,
            bind_group_layout,
            module: shader_module,
            fragment_entry,
            target_format,
            blend: None,
            sample_count: 1,
        },
    )
}
