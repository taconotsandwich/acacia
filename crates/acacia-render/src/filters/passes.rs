//! Shared GPU pass recording and render-graph pass helpers for image filters.

use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindingResource, BufferBinding, RenderPipeline, TextureView,
};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_rhi::TextureFormat;
use acacia_shader::ShaderVariantCache;

use crate::builder::PassBuilder;
use crate::context::{RenderPassContext, RenderResources};
use crate::graph::RhiRenderGraph;
use crate::resource::VirtualResourceId;

use super::gpu::{FilterGpu, FilterGpuCell, FilterGpuError, FilterKind, FilterUniformSlot};
use super::types::{
    ColorMatrixOutput, ColorMatrixSpec, FilterMask, FilterMaskMode, FilterMaskResource, FilterRegion, FilterTarget,
    SeparableBlurSpec, ShadowSpec,
};

/// Records one separable Gaussian blur pass into an active render pass.
#[allow(clippy::too_many_arguments)]
pub fn record_separable_blur(
    ctx: &mut RenderPassContext<'_>,
    gpu: &GpuDevice,
    filters: &FilterGpu,
    uniform: &FilterUniformSlot,
    target_format: TextureFormat,
    sample_count: u32,
    source: &TextureView,
    mask: Option<FilterMask<'_>>,
    spec: &SeparableBlurSpec,
) -> Result<(), FilterGpuError> {
    let (mask_view, mask_uv, mask_mode) = resolve_mask(filters, mask);
    let payload = spec.to_uniform(mask_uv, mask_mode);
    record_two_tex_filter(
        ctx,
        gpu,
        filters,
        uniform,
        FilterKind::SeparableBlur,
        target_format,
        sample_count,
        source,
        mask_view,
        &spec.region,
        bytemuck::bytes_of(&payload),
        None,
    )
}

/// Records one color-matrix pass into an active render pass.
#[allow(clippy::too_many_arguments)]
pub fn record_color_matrix(
    ctx: &mut RenderPassContext<'_>,
    gpu: &GpuDevice,
    filters: &FilterGpu,
    uniform: &FilterUniformSlot,
    target_format: TextureFormat,
    sample_count: u32,
    source: &TextureView,
    mask: Option<FilterMask<'_>>,
    spec: &ColorMatrixSpec,
) -> Result<(), FilterGpuError> {
    record_color_matrix_with_blend(
        ctx,
        gpu,
        filters,
        uniform,
        target_format,
        sample_count,
        source,
        mask,
        spec,
        None,
    )
}

/// Records one color-matrix pass with an optional target blend state.
#[allow(clippy::too_many_arguments)]
pub fn record_color_matrix_with_blend(
    ctx: &mut RenderPassContext<'_>,
    gpu: &GpuDevice,
    filters: &FilterGpu,
    uniform: &FilterUniformSlot,
    target_format: TextureFormat,
    sample_count: u32,
    source: &TextureView,
    mask: Option<FilterMask<'_>>,
    spec: &ColorMatrixSpec,
    blend: Option<acacia_rhi::BlendState>,
) -> Result<(), FilterGpuError> {
    let (mask_view, mask_uv, mask_mode) = resolve_mask(filters, mask);
    let payload = spec.to_uniform(mask_uv, mask_mode);
    record_two_tex_filter(
        ctx,
        gpu,
        filters,
        uniform,
        FilterKind::ColorMatrix,
        target_format,
        sample_count,
        source,
        mask_view,
        &spec.region,
        bytemuck::bytes_of(&payload),
        blend,
    )
}

/// Records an identity color-matrix upscale pass (`Linear`, `Nearest`, or
/// `SharpBilinear`) over `dest_rect` with an optional target blend state.
#[allow(clippy::too_many_arguments)]
pub fn record_upscale_with_blend(
    ctx: &mut RenderPassContext<'_>,
    gpu: &GpuDevice,
    filters: &FilterGpu,
    uniform: &FilterUniformSlot,
    target_format: TextureFormat,
    sample_count: u32,
    source: &TextureView,
    source_size: (u32, u32),
    dest_rect: [u32; 4],
    upscale: crate::driver::OutputUpscale,
    blend: Option<acacia_rhi::BlendState>,
) -> Result<(), FilterGpuError> {
    let region = FilterRegion {
        source_uv: upscale.source_uv,
        ..FilterRegion::full()
    }
    .with_viewport([
        dest_rect[0] as f32,
        dest_rect[1] as f32,
        dest_rect[2] as f32,
        dest_rect[3] as f32,
    ])
    .with_scissor(dest_rect);
    let spec = ColorMatrixSpec {
        rows: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]],
        alpha_scale: 1.0,
        saturation: 1.0,
        alpha_mode: super::types::ColorMatrixAlphaMode::HdrStraight,
        region,
    };
    let mut payload = spec.to_uniform([0.0, 0.0, 1.0, 1.0], FilterMaskMode::None);
    payload.upscale = upscale.shader_params(source_size, (dest_rect[2], dest_rect[3]));
    record_two_tex_filter(
        ctx,
        gpu,
        filters,
        uniform,
        FilterKind::ColorMatrix,
        target_format,
        sample_count,
        source,
        filters.default_mask_view(),
        &region,
        bytemuck::bytes_of(&payload),
        blend,
    )
}

/// Records the output stage's color-matrix pass, over all of `source`, into
/// an active render pass.
#[allow(clippy::too_many_arguments)]
pub(crate) fn record_color_matrix_output(
    ctx: &mut RenderPassContext<'_>,
    gpu: &GpuDevice,
    filters: &FilterGpu,
    uniform: &FilterUniformSlot,
    target_format: TextureFormat,
    sample_count: u32,
    source: &TextureView,
    output: &ColorMatrixOutput,
) -> Result<(), FilterGpuError> {
    let payload = output.to_uniform();
    record_two_tex_filter(
        ctx,
        gpu,
        filters,
        uniform,
        FilterKind::ColorMatrix,
        target_format,
        sample_count,
        source,
        filters.default_mask_view(),
        &FilterRegion::full(),
        bytemuck::bytes_of(&payload),
        None,
    )
}

/// Records one blurred drop-shadow pass into an active render pass.
#[allow(clippy::too_many_arguments)]
pub fn record_shadow(
    ctx: &mut RenderPassContext<'_>,
    gpu: &GpuDevice,
    filters: &FilterGpu,
    uniform: &FilterUniformSlot,
    target_format: TextureFormat,
    sample_count: u32,
    above: &TextureView,
    shadow: &TextureView,
    mask: Option<FilterMask<'_>>,
    spec: &ShadowSpec,
) -> Result<(), FilterGpuError> {
    if is_empty_scissor(&spec.region) {
        return Ok(());
    }
    let (mask_view, mask_uv, mask_mode) = resolve_mask(filters, mask);
    let payload = spec.to_uniform(mask_uv, mask_mode);
    let bytes = bytemuck::bytes_of(&payload);
    let pipeline = filters.pipeline(gpu, FilterKind::Shadow, target_format, sample_count)?;
    let uniform_buffer = upload_slot(ctx, gpu, uniform, bytes)?;
    let bind_group = gpu
        .create_bind_group(&BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("acacia_filter_shadow_bg"),
            layout: filters.shadow_layout(),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(above),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(shadow),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::TextureView(mask_view),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::Sampler(filters.linear_sampler()),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: &uniform_buffer,
                        offset: 0,
                        size: {
                            let size = bytes.len() as u64;
                            (size > 0).then_some(size)
                        },
                    }),
                },
            ],
        })
        .map_err(|source| FilterGpuError::CreateBindGroup {
            label: "shadow filter",
            source,
        })?;
    draw_filter_quad(ctx, &pipeline, &bind_group, &spec.region);
    Ok(())
}

/// Adds a [`RhiRenderGraph`] pass running [`record_separable_blur`].
pub fn add_separable_blur_pass(
    graph: &mut RhiRenderGraph,
    pass_name: &str,
    source_name: &str,
    target: FilterTarget,
    mask: Option<FilterMaskResource>,
    spec: SeparableBlurSpec,
    uniform: FilterUniformSlot,
) {
    add_two_tex_filter_pass(
        graph,
        pass_name,
        source_name,
        target,
        mask,
        uniform,
        move |ctx, gpu, filters, slot, format, source, mask| {
            record_separable_blur(ctx, gpu, filters, slot, format, 1, source, mask, &spec)
        },
    );
}

/// Adds a [`RhiRenderGraph`] pass running [`record_color_matrix`].
pub fn add_color_matrix_pass(
    graph: &mut RhiRenderGraph,
    pass_name: &str,
    source_name: &str,
    target: FilterTarget,
    mask: Option<FilterMaskResource>,
    spec: ColorMatrixSpec,
    uniform: FilterUniformSlot,
) {
    add_color_matrix_pass_with_blend(graph, pass_name, source_name, target, mask, spec, uniform, None);
}

/// Adds a [`RhiRenderGraph`] pass running [`record_color_matrix_with_blend`].
#[allow(clippy::too_many_arguments)]
pub fn add_color_matrix_pass_with_blend(
    graph: &mut RhiRenderGraph,
    pass_name: &str,
    source_name: &str,
    target: FilterTarget,
    mask: Option<FilterMaskResource>,
    spec: ColorMatrixSpec,
    uniform: FilterUniformSlot,
    blend: Option<acacia_rhi::BlendState>,
) {
    add_two_tex_filter_pass(
        graph,
        pass_name,
        source_name,
        target,
        mask,
        uniform,
        move |ctx, gpu, filters, slot, format, source, mask| {
            record_color_matrix_with_blend(ctx, gpu, filters, slot, format, 1, source, mask, &spec, blend)
        },
    );
}

/// Adds a [`RhiRenderGraph`] pass running [`record_upscale_with_blend`], reading
/// the allocated dimensions of `source_name` at execution time.
#[allow(clippy::too_many_arguments)]
pub fn add_upscale_pass_with_blend(
    graph: &mut RhiRenderGraph,
    pass_name: &str,
    source_name: &str,
    target: FilterTarget,
    dest_rect: [u32; 4],
    upscale: crate::driver::OutputUpscale,
    uniform: FilterUniformSlot,
    blend: Option<acacia_rhi::BlendState>,
) {
    let cell = FilterGpuCell::new();
    let label = pass_name.to_owned();
    let source = source_name.to_owned();
    let target_format = target.format();
    graph.add_pass(pass_name, move |b| {
        let source_id = b.read(&source);
        declare_filter_target(b, &target);
        b.set_execute_with_world(move |ctx, world, res| {
            let Some(source_handle) = res.allocations.texture_handle(source_id) else {
                tracing::warn!("{label}: source texture `{source}` unavailable");
                return;
            };
            let Ok(source_view) = res.textures.view(source_handle) else {
                tracing::warn!("{label}: source view `{source}` unavailable");
                return;
            };
            let source_size = res
                .textures
                .texture(source_handle)
                .map(|tex| (tex.width().max(1), tex.height().max(1)))
                .unwrap_or((dest_rect[2].max(1), dest_rect[3].max(1)));
            let Some(filters) = resolve_world_filters(world, &cell, res.gpu) else {
                return;
            };
            if let Err(error) = record_upscale_with_blend(
                ctx,
                res.gpu,
                &filters,
                &uniform,
                target_format,
                1,
                source_view,
                source_size,
                dest_rect,
                upscale,
                blend,
            ) {
                tracing::warn!("{label} failed: {error}");
            }
        });
    });
}

#[allow(clippy::type_complexity)]
fn add_two_tex_filter_pass(
    graph: &mut RhiRenderGraph,
    pass_name: &str,
    source_name: &str,
    target: FilterTarget,
    mask: Option<FilterMaskResource>,
    uniform: FilterUniformSlot,
    record: impl Fn(
        &mut RenderPassContext<'_>,
        &GpuDevice,
        &FilterGpu,
        &FilterUniformSlot,
        TextureFormat,
        &TextureView,
        Option<FilterMask<'_>>,
    ) -> Result<(), FilterGpuError>
    + Send
    + Sync
    + 'static,
) {
    let cell = FilterGpuCell::new();
    let label = pass_name.to_owned();
    let source = source_name.to_owned();
    let target_format = target.format();
    graph.add_pass(pass_name, move |b| {
        let source_id = b.read(&source);
        let mask_id = mask.as_ref().map(|mask_res| b.read(&mask_res.name));
        declare_filter_target(b, &target);
        b.set_execute_with_world(move |ctx, world, res| {
            let Some(source_view) = graph_texture_view(res, source_id) else {
                tracing::warn!("{label}: source texture `{source}` unavailable");
                return;
            };
            let mask_view = mask_id.and_then(|id| graph_texture_view(res, id));
            if mask_id.is_some() && mask_view.is_none() {
                tracing::warn!("{label}: mask texture unavailable");
                return;
            }
            let Some(filters) = resolve_world_filters(world, &cell, res.gpu) else {
                return;
            };
            let mask_ref = mask.as_ref().zip(mask_view).map(|(m, view)| FilterMask {
                view,
                uv_bounds: m.uv_bounds,
                mode: m.mode,
            });
            if let Err(error) = record(ctx, res.gpu, &filters, &uniform, target_format, source_view, mask_ref) {
                tracing::warn!("{label} failed: {error}");
            }
        });
    });
}

/// Adds a [`RhiRenderGraph`] pass running [`record_shadow`].
#[allow(clippy::too_many_arguments)]
pub fn add_shadow_pass(
    graph: &mut RhiRenderGraph,
    pass_name: &str,
    above_name: &str,
    shadow_name: &str,
    target: FilterTarget,
    mask: Option<FilterMaskResource>,
    spec: ShadowSpec,
    uniform: FilterUniformSlot,
) {
    let cell = FilterGpuCell::new();
    let label = pass_name.to_owned();
    let above = above_name.to_owned();
    let shadow = shadow_name.to_owned();
    let target_format = target.format();
    graph.add_pass(pass_name, move |b| {
        let above_id = b.read(&above);
        let shadow_id = b.read(&shadow);
        let mask_id = mask.as_ref().map(|mask_res| b.read(&mask_res.name));
        declare_filter_target(b, &target);
        b.set_execute_with_world(move |ctx, world, res| {
            let (Some(above_view), Some(shadow_view)) =
                (graph_texture_view(res, above_id), graph_texture_view(res, shadow_id))
            else {
                tracing::warn!("{label}: shadow source textures unavailable");
                return;
            };
            let mask_view = mask_id.and_then(|id| graph_texture_view(res, id));
            if mask_id.is_some() && mask_view.is_none() {
                tracing::warn!("{label}: mask texture unavailable");
                return;
            }
            let Some(filters) = resolve_world_filters(world, &cell, res.gpu) else {
                return;
            };
            let mask_ref = mask.as_ref().zip(mask_view).map(|(m, view)| FilterMask {
                view,
                uv_bounds: m.uv_bounds,
                mode: m.mode,
            });
            if let Err(error) = record_shadow(
                ctx,
                res.gpu,
                &filters,
                &uniform,
                target_format,
                1,
                above_view,
                shadow_view,
                mask_ref,
                &spec,
            ) {
                tracing::warn!("{label} failed: {error}");
            }
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn record_two_tex_filter(
    ctx: &mut RenderPassContext<'_>,
    gpu: &GpuDevice,
    filters: &FilterGpu,
    uniform: &FilterUniformSlot,
    kind: FilterKind,
    target_format: TextureFormat,
    sample_count: u32,
    source: &TextureView,
    mask: &TextureView,
    region: &FilterRegion,
    bytes: &[u8],
    blend: Option<acacia_rhi::BlendState>,
) -> Result<(), FilterGpuError> {
    if is_empty_scissor(region) {
        return Ok(());
    }
    let pipeline = filters.pipeline_with_blend(gpu, kind, target_format, sample_count, blend)?;
    let uniform_buffer = upload_slot(ctx, gpu, uniform, bytes)?;
    let bind_group = gpu
        .create_bind_group(&BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some(kind.label()),
            layout: filters.two_tex_layout(),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(source),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(mask),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(filters.linear_sampler()),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: &uniform_buffer,
                        offset: 0,
                        size: {
                            let size = bytes.len() as u64;
                            (size > 0).then_some(size)
                        },
                    }),
                },
            ],
        })
        .map_err(|source| FilterGpuError::CreateBindGroup {
            label: kind.label(),
            source,
        })?;
    draw_filter_quad(ctx, &pipeline, &bind_group, region);
    Ok(())
}

fn draw_filter_quad(
    ctx: &mut RenderPassContext<'_>,
    pipeline: &RenderPipeline,
    bind_group: &acacia_gpu::api::BindGroup,
    region: &FilterRegion,
) {
    let pass = ctx.pass();
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind_group, &[]);
    if let Some([x, y, w, h]) = region.viewport {
        pass.set_viewport(x, y, w, h, 0.0, 1.0);
    }
    if let Some([x, y, w, h]) = region.scissor {
        pass.set_scissor_rect(x, y, w, h);
    }
    pass.draw(0..6, 0..1);
}

fn is_empty_scissor(region: &FilterRegion) -> bool {
    matches!(region.scissor, Some([_, _, w, h]) if w == 0 || h == 0)
}

fn resolve_mask<'a>(
    filters: &'a FilterGpu,
    mask: Option<FilterMask<'a>>,
) -> (&'a TextureView, [f32; 4], FilterMaskMode) {
    match mask {
        Some(mask) => (mask.view, mask.uv_bounds, mask.mode),
        None => (filters.default_mask_view(), [0.0, 0.0, 1.0, 1.0], FilterMaskMode::None),
    }
}

fn upload_slot(
    ctx: &mut RenderPassContext<'_>,
    gpu: &GpuDevice,
    uniform: &FilterUniformSlot,
    bytes: &[u8],
) -> Result<acacia_gpu::api::Buffer, FilterGpuError> {
    uniform
        .slot_buffer()
        .write(gpu, bytes, |buffer, slice| ctx.write_buffer(buffer, 0, slice))
        .map_err(|source: GpuError| FilterGpuError::UploadUniforms { source })
}

fn declare_filter_target(b: &mut PassBuilder<'_>, target: &FilterTarget) -> VirtualResourceId {
    match target {
        FilterTarget::ColorMatching { name, format, matching } => b.write_color_matching(name, *format, matching),
        FilterTarget::Color { name, format } => b.write_color(name, *format),
        FilterTarget::Existing { name, .. } => b.write_to(name),
    }
}

fn graph_texture_view<'a>(res: &'a RenderResources<'_>, id: VirtualResourceId) -> Option<&'a TextureView> {
    let handle = res.allocations.texture_handle(id)?;
    res.textures.view(handle).ok()
}

fn resolve_world_filters(world: &World, cell: &FilterGpuCell, gpu: &GpuDevice) -> Option<FilterGpu> {
    let Some(shaders) = world.get_resource::<ShaderVariantCache>() else {
        tracing::warn!("shared filter pass requires ShaderVariantCache");
        return None;
    };
    match FilterGpu::resolve(Some(world), cell, gpu, &shaders) {
        Ok(filters) => Some(filters),
        Err(error) => {
            tracing::warn!("shared filter shaders unavailable: {error}");
            None
        }
    }
}
