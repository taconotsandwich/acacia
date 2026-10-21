//! Screen-Space Reflections (SSR) feature. Computes reflections via
//! hierarchical-Z (HiZ) traversal of a min-depth screen-space pyramid, then
//! composites the result back into the HDR buffer.
//!
//! SSR is self-contained: it builds its OWN min-depth pyramid from
//! `depth_linear` in an SSR-owned `ssr_hiz` prepass (reusing the shared
//! `hiz_build.wgsl` shader and the `acacia-post::hiz` mip layout), so HiZ
//! traversal works whether or not the occlusion-culling `HiZBuildFeature` is
//! registered. If the pyramid is unavailable (degenerate viewport), the trace
//! shader falls back to a uniform linear march.

use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, BufferBindingType, ColorTargetState,
    ComputePass, ComputePipeline, ComputePipelineDescriptor, FilterMode, FragmentState,
    PipelineCompilationOptions, PipelineLayoutDescriptor, RenderPipeline, RenderPipelineDescriptor,
    SamplerBindingType, SamplerDescriptor, ShaderModuleDescriptor, StorageTextureAccess,
    TexelCopyBufferLayout, TexelCopyTextureInfo, Texture, TextureDescriptor, TextureSampleType,
    TextureView, TextureViewDescriptor, TextureViewDimension, VertexState,
};
use acacia_gpu::{
    BlendState, BufferUsages, ColorWrites, Extent3d, GpuDevice, GpuError, MultisampleState,
    Origin3d, PrimitiveState, PrimitiveTopology, ShaderArtifactPackage, ShaderStages,
    StreamedBuffer, StreamedBuffers, TextureAspect, TextureDimension, TextureFormat, TextureUsages,
};
use acacia_light3d::{IblPrefilteredEnv, PREFILTER_MIP_COUNT};
use acacia_render::context::ComputePassContext;
use acacia_render::feature::{PipelineSlot, RenderFeature, RenderingPath, RenderingPaths};
use acacia_render::graph::RenderGraph;
use acacia_render::RenderTargetSettings;
use acacia_render3d::render_camera3d;
use acacia_render3d::skybox::Skybox;
use glam::Mat4;

use crate::pipeline_cache::{PostPipelineCell, PostPipelineKey};
use crate::ssr_temporal::{SsrTemporalState, DISOCCLUSION_TOLERANCE};
use crate::uniforms::{HiZParamsGpu, SsrParamsGpu, SsrTemporalParamsGpu};
use crate::SsrConfig;

include!("ssr/resources.rs");
include!("ssr/composite.rs");
include!("ssr/build.rs");

/// Screen-Space Reflections via hierarchical-Z traversal.
///
/// Creates three passes:
/// 1. `"ssr_hiz"` (compute): builds a min-depth HiZ pyramid from
///    `"depth_linear"` into the `"ssr_hiz_pyramid"` storage buffer, so SSR has
///    its own depth mip chain independent of occlusion culling.
/// 2. `"ssr"` (compute): HiZ-traverses the pyramid to find reflection hits,
///    writing an Rgba16Float `"ssr_result"` texture (RGB = reflected colour,
///    A = confidence/fade). Misses sample the env cubemap.
/// 3. `"ssr_composite"` (render): fullscreen pass that alpha-blends
///    `"ssr_result"` over the existing `"hdr"` colour buffer.
pub struct SsrFeature {
    config: SsrConfig,
    /// Build-once cache for the SSR compute pipeline. Keyed on the
    /// `f16`/`f32` shader variant.
    pipelines: Arc<PostPipelineCell<SsrPipelines>>,
    /// Build-once cache for the SSR composite pipeline. Keyed on the format
    /// and sample count of "hdr".
    composite: Arc<PostPipelineCell<SsrCompositePipeline>>,
    hiz_params: StreamedBuffers,
    params: StreamedBuffer,
    temporal_params: StreamedBuffer,
}

impl SsrFeature {
    pub fn new() -> Self {
        Self::with_config(SsrConfig::default())
    }

    pub fn with_config(config: SsrConfig) -> Self {
        Self {
            config,
            pipelines: PostPipelineCell::new(),
            composite: PostPipelineCell::new(),
            hiz_params: StreamedBuffers::new("ssr_hiz_params", BufferUsages::UNIFORM),
            params: StreamedBuffer::new("ssr_params_buffer", BufferUsages::UNIFORM),
            temporal_params: StreamedBuffer::new("ssr_temporal_params_buf", BufferUsages::UNIFORM),
        }
    }
}

impl Default for SsrFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderFeature for SsrFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::ssr"
    }

    // It traces the depth copy and the G-buffer's normals and roughness.
    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }

    fn name(&self) -> &str {
        "Screen-Space Reflections"
    }

    fn description(&self) -> &str {
        "Computes screen-space reflections via hierarchical-Z depth traversal"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("hdr".into()),
            PipelineSlot::Color("depth_linear".into()),
            PipelineSlot::Color("normal".into()),
            PipelineSlot::Color("metallic_roughness".into()),
        ]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ssr_result".into())]
    }

    ssr_build!();

    fn is_active(&self) -> bool {
        self.config.enabled
    }
}

/// Copy the resolved SSR (`resolved_view`, the texture the composite consumes)
/// into the persistent `ssr_history`, this frame's `depth_view` into
/// `prev_depth`, and record the current view-projection — seeding next frame's
/// reprojection.
///
/// Folded into whichever live compute pass produced the resolved SSR (the `ssr`
/// trace pass on the first frame, or the `ssr_temporal` resolve pass once
/// history exists), so it is never dead-eliminated. It runs AFTER that pass's
/// own dispatch, so on the temporal path it overwrites `ssr_history` only after
/// the resolve already consumed last frame's copy. Both copies write ONLY the
/// persistent textures, never `ssr_result`/`ssr_result_temporal`/`hdr`, so
/// single-frame output stays byte-identical.
#[allow(clippy::too_many_arguments)]
fn store_ssr_history(
    state: &SsrTemporalState,
    gpu: &GpuDevice,
    pass: &mut ComputePass<'_>,
    resolved_view: &TextureView,
    depth_view: Option<&TextureView>,
    view_proj: Mat4,
    vp_width: u32,
    vp_height: u32,
    shader_packages: &SsrShaderPackages,
) -> Result<(), GpuError> {
    let (ssr_history, prev_depth) = state.ensure_size(gpu, vp_width, vp_height)?;

    // Resolved SSR -> ssr_history (Rgba16Float, full-res).
    let history_view = ssr_history.create_view(&TextureViewDescriptor::default());
    let history_copy = shader_packages.history_copy.as_ref().ok_or_else(|| {
        GpuError::ShaderCompilation("baked SSR history-copy package missing".to_string())
    })?;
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
    if let Some(depth_view) = depth_view {
        let prev_depth_view = prev_depth.create_view(&TextureViewDescriptor::default());
        let depth_copy = shader_packages.depth_copy.as_ref().ok_or_else(|| {
            GpuError::ShaderCompilation("baked depth history-copy package missing".to_string())
        })?;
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
    }

    state.record_history(view_proj);
    Ok(())
}

#[cfg(test)]
#[path = "tests/ssr/mod.rs"]
mod tests;
