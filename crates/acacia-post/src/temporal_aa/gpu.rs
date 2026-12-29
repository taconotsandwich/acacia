//! The pipeline and bindings [`AcaciaTemporalAntiAliasingFeature`](super::AcaciaTemporalAntiAliasingFeature)
//! resolves with: the scene colour, the history, the view's depth, its
//! motion, a linear sampler, the parameters and its reactive pixels.

use crate::fullscreen::{SingleFullscreenPipelineDesc, create_single_layout_fullscreen_pipeline};
use acacia_core::FilterMode;
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, Buffer, BufferInitDescriptor,
    RenderPipeline, Sampler, ShaderModuleDescriptor, TextureView,
};
use acacia_gpu::{GpuDevice, GpuError, api::ShaderArtifactPackage};
use acacia_render::{RenderResources, VirtualResourceId};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, SamplerBindingType,
    SamplerDescriptor, TextureSampleType, TextureViewDescriptor, TextureViewDimension,
};
use acacia_rhi::{BufferUsages, ShaderStages, TextureAspect, TextureFormat};

use crate::uniforms::TemporalAaParamsGpu;

/// The resolve pipeline, which draws `temporal_hdr` at its format and
/// sample count.
pub(super) struct ResolvePipeline {
    pub(super) layout: BindGroupLayout,
    pub(super) pipeline: RenderPipeline,
}

impl ResolvePipeline {
    pub(super) fn build(
        gpu: &GpuDevice,
        package: &ShaderArtifactPackage,
        format: TextureFormat,
        sample_count: u32,
    ) -> Result<Self, GpuError> {
        let layout = bind_group_layout(gpu)?;
        let module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("temporal_aa"),
            package,
        })?;
        let pipeline = create_single_layout_fullscreen_pipeline(
            gpu,
            SingleFullscreenPipelineDesc {
                label: "temporal_resolve",
                bind_group_layout: &layout,
                module: &module,
                fragment_entry: "fs_main",
                target_format: format,
                blend: None,
                sample_count,
            },
        )?;
        Ok(Self { layout, pipeline })
    }
}

fn bind_group_layout(gpu: &GpuDevice) -> Result<BindGroupLayout, GpuError> {
    let visibility = ShaderStages::FRAGMENT;
    let texture = |binding, sample_type| BindGroupLayoutEntry {
        binding,
        visibility,
        ty: BindingType::Texture {
            sample_type,
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let color = TextureSampleType::Float { filterable: true };
    gpu.create_bind_group_layout(
        &BindGroupLayoutDescriptor::new(vec![
            texture(0, color),
            texture(1, color),
            texture(2, TextureSampleType::Depth),
            texture(3, color),
            BindGroupLayoutEntry {
                binding: 4,
                visibility,
                ty: BindingType::Sampler(SamplerBindingType::Filtering),
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 5,
                visibility,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            texture(6, color),
        ])
        .with_label("temporal_aa"),
    )
}

/// The sampled view of the graph texture `id`, resolved when it is drawn
/// multisampled, and its size.
pub(crate) fn texture_view<'r>(
    resources: &'r RenderResources<'_>,
    id: VirtualResourceId,
) -> Option<(&'r TextureView, (u32, u32))> {
    let handle = resources.allocations.texture_handle(id)?;
    let texture = resources.textures.texture(handle).ok()?;
    let size = (texture.width(), texture.height());
    Some((resources.textures.view(handle).ok()?, size))
}

/// A view of only the depth of the graph depth texture `id`, which a
/// depth-and-stencil format needs to be sampled.
pub(crate) fn depth_view(resources: &RenderResources<'_>, id: VirtualResourceId) -> Option<TextureView> {
    let handle = resources.allocations.texture_handle(id)?;
    let texture = resources.textures.texture(handle).ok()?;
    Some(texture.create_view(&TextureViewDescriptor {
        aspect: TextureAspect::DepthOnly,
        ..Default::default()
    }))
}

/// A linear sampler that clamps to the edge, so a tap past the view reads
/// the edge texel.
fn linear_sampler(gpu: &GpuDevice) -> Result<Sampler, GpuError> {
    gpu.create_sampler(&SamplerDescriptor {
        label: Some("temporal_aa".into()),
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..Default::default()
    })
}

pub(super) fn params_buffer(gpu: &GpuDevice, params: &TemporalAaParamsGpu) -> Result<Buffer, GpuError> {
    gpu.create_buffer_init(&BufferInitDescriptor {
        label: Some("temporal_aa_params"),
        contents: &params.encode(),
        usage: BufferUsages::UNIFORM,
    })
}

pub(super) struct ResolveViews<'a> {
    pub(super) scene: &'a TextureView,
    pub(super) history: &'a TextureView,
    pub(super) depth: &'a TextureView,
    pub(super) motion: &'a TextureView,
    pub(super) reactive: &'a TextureView,
}

pub(super) fn resolve_bind_group(
    gpu: &GpuDevice,
    layout: &BindGroupLayout,
    views: ResolveViews<'_>,
    params: &Buffer,
) -> Result<BindGroup, GpuError> {
    let ResolveViews {
        scene,
        history,
        depth,
        motion,
        reactive,
    } = views;
    let sampler = linear_sampler(gpu)?;
    gpu.create_bind_group(&BindGroupDescriptor {
        lifetime: acacia_rhi::BindGroupLifetime::Transient,
        label: Some("temporal_resolve"),
        layout,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(scene),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::TextureView(history),
            },
            BindGroupEntry {
                binding: 2,
                resource: BindingResource::TextureView(depth),
            },
            BindGroupEntry {
                binding: 3,
                resource: BindingResource::TextureView(motion),
            },
            BindGroupEntry {
                binding: 4,
                resource: BindingResource::Sampler(&sampler),
            },
            BindGroupEntry {
                binding: 5,
                resource: params.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 6,
                resource: BindingResource::TextureView(reactive),
            },
        ],
    })
}
