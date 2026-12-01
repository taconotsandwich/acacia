//! The pipelines and bindings [`DepthOfFieldFeature`](super::DepthOfFieldFeature)
//! draws with. Every pass binds the same four things: a colour, the view's
//! depth, a linear sampler and the lens.

use acacia_gpu::api::{
    BindGroup, BindGroupLayout, Buffer, BufferInitDescriptor, RenderPipeline, Sampler, ShaderModule,
    ShaderModuleDescriptor, TextureView,
};
use acacia_gpu::{GpuDevice, GpuError, api::ShaderArtifactPackage};
use acacia_render::RenderResources;
use acacia_rhi::{
    BlendComponent, BlendFactor, BlendOperation, BlendState, BufferUsages, TextureAspect, TextureFormat,
    TextureSampleType, TextureViewDescriptor,
};

use crate::fullscreen::{
    SingleFullscreenPipelineDesc, create_single_layout_fullscreen_pipeline, two_texture_params_bind_group,
    two_texture_params_layout,
};
use crate::uniforms::DepthOfFieldParamsGpu;

/// The setup and gather pipelines, which draw single-sampled
/// half-resolution targets.
pub(super) struct HalfPipelines {
    pub(super) layout: BindGroupLayout,
    pub(super) setup: RenderPipeline,
    pub(super) gather: RenderPipeline,
}

impl HalfPipelines {
    pub(super) fn build(
        gpu: &GpuDevice,
        package: &ShaderArtifactPackage,
        format: TextureFormat,
    ) -> Result<Self, GpuError> {
        let layout = bind_group_layout(gpu)?;
        let module = shader_module(gpu, package)?;
        let target = Target {
            format,
            sample_count: 1,
            blend: None,
        };
        Ok(Self {
            setup: render_pipeline(gpu, &module, "dof_setup", &layout, target, "fs_setup")?,
            gather: render_pipeline(gpu, &module, "dof_gather", &layout, target, "fs_gather")?,
            layout,
        })
    }
}

/// The composite pipeline, which blends the gathered colour over the scene
/// colour at its format and sample count.
pub(super) struct CompositePipeline {
    pub(super) layout: BindGroupLayout,
    pub(super) pipeline: RenderPipeline,
}

impl CompositePipeline {
    pub(super) fn build(
        gpu: &GpuDevice,
        package: &ShaderArtifactPackage,
        format: TextureFormat,
        sample_count: u32,
    ) -> Result<Self, GpuError> {
        let layout = bind_group_layout(gpu)?;
        let module = shader_module(gpu, package)?;
        let blend = BlendState {
            color: BlendComponent {
                src_factor: BlendFactor::SrcAlpha,
                dst_factor: BlendFactor::OneMinusSrcAlpha,
                operation: BlendOperation::Add,
            },
            alpha: BlendComponent {
                src_factor: BlendFactor::Zero,
                dst_factor: BlendFactor::One,
                operation: BlendOperation::Add,
            },
        };
        let target = Target {
            format,
            sample_count,
            blend: Some(blend),
        };
        let pipeline = render_pipeline(gpu, &module, "dof_composite", &layout, target, "fs_composite")?;
        Ok(Self { layout, pipeline })
    }
}

#[derive(Clone, Copy)]
struct Target {
    format: TextureFormat,
    sample_count: u32,
    blend: Option<BlendState>,
}

fn shader_module(gpu: &GpuDevice, package: &ShaderArtifactPackage) -> Result<ShaderModule, GpuError> {
    gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some("depth_of_field"),
        package,
    })
}

fn bind_group_layout(gpu: &GpuDevice) -> Result<BindGroupLayout, GpuError> {
    two_texture_params_layout(
        gpu,
        "depth_of_field",
        TextureSampleType::Float { filterable: true },
        TextureSampleType::Depth,
    )
}

fn render_pipeline(
    gpu: &GpuDevice,
    module: &ShaderModule,
    label: &'static str,
    layout: &BindGroupLayout,
    target: Target,
    fragment_entry: &'static str,
) -> Result<RenderPipeline, GpuError> {
    create_single_layout_fullscreen_pipeline(
        gpu,
        SingleFullscreenPipelineDesc {
            label,
            bind_group_layout: layout,
            module,
            fragment_entry,
            target_format: target.format,
            blend: target.blend,
            sample_count: target.sample_count,
        },
    )
}

/// The sampled view of the graph texture `name`, resolved when it is drawn
/// multisampled.
pub(super) fn texture_view<'r>(resources: &'r RenderResources<'_>, name: &str) -> Option<&'r TextureView> {
    let id = resources.resource_names.get(name)?;
    let handle = resources.allocations.texture_handle(*id)?;
    resources.textures.view(handle).ok()
}

/// A view of only the depth of the graph depth texture `name`, which a
/// depth-and-stencil format needs to be sampled.
pub(super) fn depth_view(resources: &RenderResources<'_>, name: &str) -> Option<TextureView> {
    let id = resources.resource_names.get(name)?;
    let handle = resources.allocations.texture_handle(*id)?;
    let texture = resources.textures.texture(handle).ok()?;
    Some(texture.create_view(&TextureViewDescriptor {
        aspect: TextureAspect::DepthOnly,
        ..Default::default()
    }))
}

pub(super) fn params_buffer(gpu: &GpuDevice, params: &DepthOfFieldParamsGpu) -> Result<Buffer, GpuError> {
    gpu.create_buffer_init(&BufferInitDescriptor {
        label: Some("depth_of_field_params"),
        contents: &params.encode(),
        usage: BufferUsages::UNIFORM,
    })
}

pub(super) fn bind_group(
    gpu: &GpuDevice,
    label: &'static str,
    layout: &BindGroupLayout,
    color: &TextureView,
    depth: &TextureView,
    sampler: &Sampler,
    params: &Buffer,
) -> Result<BindGroup, GpuError> {
    two_texture_params_bind_group(gpu, label, layout, color, depth, sampler, params)
}
