//! Screen-space incoming specular radiance from the previous successful
//! scene-colour frame. Opaque lighting consumes its confidence through the
//! shared indirect evaluator; scene colour is never blended by SSR.

mod build;
pub mod history;
mod resources;

use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::api::{ComputePass, TextureView};
use acacia_gpu::{GpuDevice, GpuError, StreamedBuffer, StreamedBuffers};
use acacia_render::RenderPassEvent;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot, RenderingPath};
use acacia_rhi::{BufferUsages, TextureFormat, TextureViewDescriptor};
use glam::Mat4;

use crate::SsrConfig;
use crate::pipeline_cache::{PostPipelineCell, PostPipelineKey};
use crate::ssr_temporal::SsrTemporalState;

use self::resources::{
    SsrPipelines, SsrShaderPackages, TextureCopyDispatch, build_ssr_copy_pipeline, build_ssr_hiz_pipelines,
    build_ssr_temporal_pipeline, run_texture_copy,
};

/// Traces current opaque depth and normal against retained scene radiance.
pub struct AcaciaSsrFeature {
    config: SsrConfig,
    /// Build-once cache for the SSR compute pipeline. Keyed on the
    /// `f16`/`f32` shader variant.
    pipelines: Arc<PostPipelineCell<SsrPipelines>>,
    hiz_params: StreamedBuffers,
    params: StreamedBuffer,
    temporal_params: StreamedBuffer,
}

impl AcaciaSsrFeature {
    pub fn new() -> Self {
        Self::with_config(SsrConfig::default())
    }

    pub fn with_config(config: SsrConfig) -> Self {
        Self {
            config,
            pipelines: PostPipelineCell::new(),
            hiz_params: StreamedBuffers::new("ssr_hiz_params", BufferUsages::UNIFORM),
            params: StreamedBuffer::new("ssr_params_buffer", BufferUsages::UNIFORM),
            temporal_params: StreamedBuffer::new("ssr_temporal_params_buf", BufferUsages::UNIFORM),
        }
    }
}

impl Default for AcaciaSsrFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl AcaciaRenderFeature for AcaciaSsrFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::ssr"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterGBuffer)
    }

    fn order(&self) -> i32 {
        400
    }

    fn name(&self) -> &str {
        "Screen-Space Reflections"
    }

    fn description(&self) -> &str {
        "Computes screen-space reflections via hierarchical-Z depth traversal"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            self.build_passes(graph, world);
        });
    }

    fn is_active(&self) -> bool {
        self.config.enabled
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaSsrFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("depth_linear".into()),
            PipelineSlot::Color("normal".into()),
            PipelineSlot::Color("metallic_roughness".into()),
        ]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ssr_result".into())]
    }

    fn warm(&self, world: &World, _path: RenderingPath) -> Result<(), acacia_render::PipelineWarmupError> {
        if !self.is_active()
            || !self.draws_in_output(world)
            || world
                .get_resource::<acacia_render::CurrentRenderView>()
                .is_none_or(|view| view.space != acacia_render::RenderViewSpace::World3D)
        {
            return Ok(());
        }
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return Ok(());
        };
        let shaders = SsrShaderPackages::from_world(world);
        let supports_f16 = gpu.supports_f16();
        let trace = shaders
            .trace(supports_f16)
            .ok_or(acacia_render::PipelineWarmupError::MissingResource(
                "baked SSR trace package missing",
            ))?;
        let temporal = shaders
            .temporal
            .as_ref()
            .ok_or(acacia_render::PipelineWarmupError::MissingResource(
                "baked SSR temporal package missing",
            ))?;
        let hiz = shaders
            .hiz
            .as_ref()
            .ok_or(acacia_render::PipelineWarmupError::MissingResource(
                "baked SSR Hi-Z package missing",
            ))?;
        let history_copy = shaders
            .history_copy
            .as_ref()
            .ok_or(acacia_render::PipelineWarmupError::MissingResource(
                "baked SSR history-copy package missing",
            ))?;
        let depth_copy = shaders
            .depth_copy
            .as_ref()
            .ok_or(acacia_render::PipelineWarmupError::MissingResource(
                "baked depth history-copy package missing",
            ))?;
        self.pipelines
            .get_or_try_build(PostPipelineKey::variant_only(supports_f16, gpu.id()), || {
                SsrPipelines::build(&gpu, trace)
            })?;
        build_ssr_hiz_pipelines(&gpu, hiz)?;
        build_ssr_temporal_pipeline(&gpu, temporal)?;
        for (package, format) in [
            (history_copy, TextureFormat::Rgba16Float),
            (depth_copy, TextureFormat::R32Float),
        ] {
            build_ssr_copy_pipeline(&gpu, package, format)?;
        }
        Ok(())
    }
}

/// Copy the resolved SSR (`resolved_view`, the texture lighting samples) into
/// the persistent `ssr_history`, this frame's `depth_view` into
/// `prev_depth`, and record the current view-projection — seeding next frame's
/// reprojection.
///
/// Folded into whichever live compute pass produced the resolved SSR (the `ssr`
/// trace pass on the first frame, or the `ssr_temporal` resolve pass once
/// history exists), so it is never dead-eliminated. It runs AFTER that pass's
/// own dispatch, so on the temporal path it overwrites `ssr_history` only after
/// the resolve already consumed last frame's copy. Both copies write ONLY the
/// persistent textures, never `ssr_result`/`hdr`, so single-frame output stays
/// byte-identical.
#[allow(clippy::too_many_arguments)]
fn store_ssr_history(
    state: &SsrTemporalState,
    gpu: &GpuDevice,
    pass: &mut ComputePass<'_>,
    resolved_view: &TextureView,
    depth_view: &TextureView,
    view_proj: Mat4,
    vp_width: u32,
    vp_height: u32,
    shader_packages: &SsrShaderPackages,
) -> Result<(), GpuError> {
    let (ssr_history, prev_depth) = state.ensure_size(gpu, vp_width, vp_height)?;

    // Resolved SSR -> ssr_history (Rgba16Float, full-res).
    let history_view = ssr_history.create_view(&TextureViewDescriptor::default());
    let history_copy = shader_packages
        .history_copy
        .as_ref()
        .ok_or_else(|| GpuError::ShaderCompilation("baked SSR history-copy package missing".to_string()))?;
    run_texture_copy(
        gpu,
        pass,
        TextureCopyDispatch {
            src: resolved_view,
            dst: &history_view,
            extent: [vp_width, vp_height],
            format: TextureFormat::Rgba16Float,
            shader_package: history_copy,
        },
    )?;

    // This frame's depth -> prev_depth (R32Float, full-res), reusing the SSAO
    // R32 copy shader.
    let prev_depth_view = prev_depth.create_view(&TextureViewDescriptor::default());
    let depth_copy = shader_packages
        .depth_copy
        .as_ref()
        .ok_or_else(|| GpuError::ShaderCompilation("baked depth history-copy package missing".to_string()))?;
    run_texture_copy(
        gpu,
        pass,
        TextureCopyDispatch {
            src: depth_view,
            dst: &prev_depth_view,
            extent: [vp_width, vp_height],
            format: TextureFormat::R32Float,
            shader_package: depth_copy,
        },
    )?;

    state.record_history(view_proj);
    Ok(())
}

#[cfg(test)]
#[path = "tests/ssr/mod.rs"]
mod tests;
