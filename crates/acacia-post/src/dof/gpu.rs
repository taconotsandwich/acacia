//! The pipelines and bindings [`DepthOfFieldFeature`](super::DepthOfFieldFeature)
//! draws with. Every pass binds the same four things: a colour, the view's
//! depth, a linear sampler and the lens.

use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Buffer, BufferBindingType,
    BufferInitDescriptor, ColorTargetState, FilterMode, FragmentState, PipelineCompilationOptions,
    PipelineLayoutDescriptor, RenderPipeline, RenderPipelineDescriptor, Sampler,
    SamplerBindingType, SamplerDescriptor, ShaderModule, ShaderModuleDescriptor, TextureSampleType,
    TextureView, TextureViewDescriptor, TextureViewDimension, VertexState,
};
use acacia_gpu::{
    BlendComponent, BlendFactor, BlendOperation, BlendState, BufferUsages, ColorWrites, GpuDevice,
    GpuError, MultisampleState, PrimitiveState, PrimitiveTopology, ShaderArtifactPackage,
    ShaderStages, TextureAspect, TextureFormat,
};
use acacia_render::RenderResources;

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
        // The composite's alpha says how much of the gathered colour covers
        // the scene; the scene keeps its own alpha.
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
        let pipeline = render_pipeline(
            gpu,
            &module,
            "dof_composite",
            &layout,
            target,
            "fs_composite",
        )?;
        Ok(Self { layout, pipeline })
    }
}

#[derive(Clone, Copy)]
struct Target {
    format: TextureFormat,
    sample_count: u32,
    blend: Option<BlendState>,
}

fn shader_module(
    gpu: &GpuDevice,
    package: &ShaderArtifactPackage,
) -> Result<ShaderModule, GpuError> {
    gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some("depth_of_field"),
        package,
    })
}

fn bind_group_layout(gpu: &GpuDevice) -> Result<BindGroupLayout, GpuError> {
    let visibility = ShaderStages::FRAGMENT;
    gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("depth_of_field"),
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
                    sample_type: TextureSampleType::Depth,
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

fn render_pipeline(
    gpu: &GpuDevice,
    module: &ShaderModule,
    label: &'static str,
    layout: &BindGroupLayout,
    target: Target,
    fragment_entry: &'static str,
) -> Result<RenderPipeline, GpuError> {
    let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    })?;
    let targets = [Some(ColorTargetState {
        format: target.format,
        blend: target.blend,
        write_mask: ColorWrites::ALL,
    })];
    gpu.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&pipeline_layout),
        vertex: VertexState {
            module,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: PipelineCompilationOptions::default(),
        },
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: MultisampleState {
            count: target.sample_count,
            ..Default::default()
        },
        fragment: Some(FragmentState {
            module,
            entry_point: Some(fragment_entry),
            targets: &targets,
            compilation_options: PipelineCompilationOptions::default(),
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// The sampled view of the graph texture `name`, resolved when it is drawn
/// multisampled.
pub(super) fn texture_view<'r>(
    resources: &'r RenderResources<'_>,
    name: &str,
) -> Option<&'r TextureView> {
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

/// A linear sampler that clamps to the edge, so a tap past the view reads
/// the edge texel.
pub(super) fn linear_sampler(gpu: &GpuDevice) -> Result<Sampler, GpuError> {
    gpu.create_sampler(&SamplerDescriptor {
        label: Some("depth_of_field"),
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..Default::default()
    })
}

pub(super) fn params_buffer(
    gpu: &GpuDevice,
    params: &DepthOfFieldParamsGpu,
) -> Result<Buffer, GpuError> {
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
    gpu.create_bind_group(&BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(color),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::TextureView(depth),
            },
            BindGroupEntry {
                binding: 2,
                resource: BindingResource::Sampler(sampler),
            },
            BindGroupEntry {
                binding: 3,
                resource: params.as_entire_binding(),
            },
        ],
    })
}
