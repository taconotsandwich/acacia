use acacia_core::Color;
use acacia_ecs::World;
use acacia_gpu::GpuDevice;
use acacia_shader::ShaderVariantCache;

use crate::context::{RenderPassContext, RenderResources};
use crate::error::RenderGraphError;
use crate::filters::{
    BlurAxis, ColorMatrixAlphaMode, ColorMatrixSpec, FilterGpu, FilterGpuCell, FilterRegion, FilterUniformSlot,
    SeparableBlurSpec, record_color_matrix, record_separable_blur, record_upscale_with_blend,
};
use crate::resource::VirtualResourceId;

use super::super::hooks::{
    PassGlobals, PassKeywords, RenderGraphBlitInvocation, RenderGraphCompositeBlitHook, RenderGraphMaterialExecutor,
};
use super::DepthAccess;

#[expect(
    clippy::too_many_arguments,
    reason = "internal blit executor receives resolved resources and pass state"
)]
pub(super) fn execute_blit(
    ctx: &mut RenderPassContext<'_>,
    world: &World,
    res: &RenderResources<'_>,
    filter_cell: &FilterGpuCell,
    blit_slot: &FilterUniformSlot,
    source: VirtualResourceId,
    destination: VirtualResourceId,
    tint: Color,
    material: Option<acacia_core::AssetId>,
    pass_index: u32,
    globals: &PassGlobals,
    keywords: &PassKeywords,
    is_graph_output: bool,
    native_output_rect: (u32, u32, u32, u32),
    output_upscale: crate::driver::OutputUpscale,
    label: &str,
) {
    if let Some(material_id) = material {
        if let Some(executor) = world.get_resource::<RenderGraphMaterialExecutor>() {
            let invocation = RenderGraphBlitInvocation {
                source,
                destination,
                tint,
                material: material_id,
                pass_index,
                globals,
                keywords,
            };
            executor.draw_fullscreen_blit(ctx, world, res, &invocation);
        } else {
            tracing::warn!("{label}: RenderGraphMaterialExecutor unavailable for material blit");
        }
        return;
    }

    if is_graph_output
        && tint == Color::WHITE
        && globals.is_empty()
        && keywords.is_empty()
        && let Some(composite) = world.get_resource::<RenderGraphCompositeBlitHook>()
        && composite.try_blit(ctx, world, res, source, destination, native_output_rect, output_upscale)
    {
        return;
    }

    let Some(source_handle) = res.allocations.texture_handle(source) else {
        tracing::warn!("{label}: blit source handle unavailable");
        return;
    };
    let Ok(source_view) = res.textures.view(source_handle) else {
        tracing::warn!("{label}: blit source view unavailable");
        return;
    };
    let Some(dest_handle) = res.allocations.attachment_handle(destination) else {
        tracing::warn!("{label}: blit destination handle unavailable");
        return;
    };
    let Ok(dest_texture) = res.textures.texture(dest_handle) else {
        tracing::warn!("{label}: blit destination texture unavailable");
        return;
    };
    let Some(filters) = resolve_world_filters(world, filter_cell, res.gpu) else {
        return;
    };
    if is_graph_output && tint == Color::WHITE {
        let source_size = res
            .textures
            .texture(source_handle)
            .map(|tex| (tex.width().max(1), tex.height().max(1)))
            .unwrap_or((native_output_rect.2.max(1), native_output_rect.3.max(1)));
        if let Err(error) = record_upscale_with_blend(
            ctx,
            res.gpu,
            &filters,
            blit_slot,
            dest_texture.format(),
            dest_texture.sample_count(),
            source_view,
            source_size,
            [
                native_output_rect.0,
                native_output_rect.1,
                native_output_rect.2,
                native_output_rect.3,
            ],
            output_upscale,
            None,
        ) {
            tracing::warn!("{label}: blit failed: {error}");
        }
        return;
    }
    let mut region = FilterRegion::full();
    if is_graph_output {
        region.source_uv = output_upscale.source_uv;
        region = region
            .with_viewport([
                native_output_rect.0 as f32,
                native_output_rect.1 as f32,
                native_output_rect.2 as f32,
                native_output_rect.3 as f32,
            ])
            .with_scissor([
                native_output_rect.0,
                native_output_rect.1,
                native_output_rect.2,
                native_output_rect.3,
            ]);
    }
    let spec = ColorMatrixSpec {
        rows: [
            [tint.r, 0.0, 0.0, 0.0],
            [0.0, tint.g, 0.0, 0.0],
            [0.0, 0.0, tint.b, 0.0],
        ],
        alpha_scale: tint.a,
        saturation: 1.0,
        alpha_mode: ColorMatrixAlphaMode::HdrStraight,
        region,
    };
    if let Err(error) = record_color_matrix(
        ctx,
        res.gpu,
        &filters,
        blit_slot,
        dest_texture.format(),
        dest_texture.sample_count(),
        source_view,
        None,
        &spec,
    ) {
        tracing::warn!("{label}: blit failed: {error}");
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "internal separable blur executor receives resolved axis and pass resources"
)]
pub(super) fn record_blur_axis(
    ctx: &mut RenderPassContext<'_>,
    world: &World,
    res: &RenderResources<'_>,
    filter_cell: &FilterGpuCell,
    uniform_slot: &FilterUniformSlot,
    source: VirtualResourceId,
    destination: VirtualResourceId,
    axis: BlurAxis,
    sigma: f32,
    fallback_size: (u32, u32),
    label: &str,
) {
    let Some(source_handle) = res.allocations.texture_handle(source) else {
        tracing::warn!("{label}: blur source handle unavailable");
        return;
    };
    let Ok(source_view) = res.textures.view(source_handle) else {
        tracing::warn!("{label}: blur source view unavailable");
        return;
    };
    let Some(dest_handle) = res.allocations.attachment_handle(destination) else {
        tracing::warn!("{label}: blur destination handle unavailable");
        return;
    };
    let Ok(dest_texture) = res.textures.texture(dest_handle) else {
        tracing::warn!("{label}: blur destination texture unavailable");
        return;
    };
    let surface_size = res
        .textures
        .texture(source_handle)
        .map(|tex| (tex.width().max(1), tex.height().max(1)))
        .unwrap_or(fallback_size);
    let Some(filters) = resolve_world_filters(world, filter_cell, res.gpu) else {
        return;
    };
    let spec = SeparableBlurSpec::gaussian(axis, surface_size, sigma);
    if let Err(error) = record_separable_blur(
        ctx,
        res.gpu,
        &filters,
        uniform_slot,
        dest_texture.format(),
        dest_texture.sample_count(),
        source_view,
        None,
        &spec,
    ) {
        tracing::warn!("{label}: blur failed: {error}");
    }
}

fn resolve_world_filters(world: &World, cell: &FilterGpuCell, gpu: &GpuDevice) -> Option<FilterGpu> {
    let Some(shaders) = world.get_resource::<ShaderVariantCache>() else {
        tracing::warn!("render graph filter pass requires ShaderVariantCache");
        return None;
    };
    match FilterGpu::resolve(Some(world), cell, gpu, &shaders) {
        Ok(filters) => Some(filters),
        Err(error) => {
            tracing::warn!("render graph filter shaders unavailable: {error}");
            None
        }
    }
}

pub(super) fn clone_depth_access(access: &DepthAccess) -> DepthAccess {
    match access {
        DepthAccess::Read(id) => DepthAccess::Read(*id),
        DepthAccess::Write { id, clear } => DepthAccess::Write { id: *id, clear: *clear },
    }
}

pub(super) fn push_unique(list: &mut Vec<VirtualResourceId>, id: VirtualResourceId) {
    if !list.contains(&id) {
        list.push(id);
    }
}

pub(crate) fn validate_color(color: Color) -> Result<(), RenderGraphError> {
    if !color.r.is_finite() || !color.g.is_finite() || !color.b.is_finite() || !color.a.is_finite() {
        return Err(RenderGraphError::InvalidColor);
    }
    Ok(())
}

pub(super) fn validate_depth(depth: f32) -> Result<(), RenderGraphError> {
    if !depth.is_finite() || !(0.0..=1.0).contains(&depth) {
        return Err(RenderGraphError::InvalidDepth { depth });
    }
    Ok(())
}

pub(super) fn validate_param_name(name: &str) -> Result<(), RenderGraphError> {
    if name.trim().is_empty() {
        return Err(RenderGraphError::InvalidParameterName { name: name.to_owned() });
    }
    Ok(())
}

pub(crate) fn to_rhi_color(color: Color) -> acacia_rhi::Color {
    acacia_rhi::Color {
        r: f64::from(color.r),
        g: f64::from(color.g),
        b: f64::from(color.b),
        a: f64::from(color.a),
    }
}
