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

use acacia_ecs::{GlobalTransform3D, World};
use acacia_render::camera::Camera3D;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::skybox::Skybox;
use acacia_render::{IblPrefilteredEnv, PREFILTER_MIP_COUNT};
use glam::Mat4;
use wgpu::util::DeviceExt;

use crate::pipeline_cache::{PostPipelineCell, PostPipelineKey};
use crate::ssr_temporal::{SsrTemporalState, DISOCCLUSION_TOLERANCE};
use crate::SsrConfig;

include!("ssr/resources.rs");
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
    /// Build-once cache for the SSR compute + composite pipelines, shared by
    /// both per-frame execute closures. Keyed on the `f16`/`f32` shader variant.
    pipelines: Arc<PostPipelineCell<SsrPipelines>>,
}

impl SsrFeature {
    pub fn new() -> Self {
        Self {
            config: SsrConfig::default(),
            pipelines: PostPipelineCell::new(),
        }
    }

    pub fn with_config(config: SsrConfig) -> Self {
        Self {
            config,
            pipelines: PostPipelineCell::new(),
        }
    }
}

impl Default for SsrFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderFeature for SsrFeature {
    fn id(&self) -> &'static str {
        "acacia::ssr"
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
    device: &wgpu::Device,
    pass: &mut wgpu::ComputePass<'_>,
    resolved_view: &wgpu::TextureView,
    depth_view: Option<&wgpu::TextureView>,
    view_proj: Mat4,
    vp_width: u32,
    vp_height: u32,
) {
    let (ssr_history, prev_depth) = state.ensure_size(device, vp_width, vp_height);

    // Resolved SSR -> ssr_history (Rgba16Float, full-res).
    let history_view = ssr_history.create_view(&wgpu::TextureViewDescriptor::default());
    run_texture_copy(
        device,
        pass,
        TextureCopyDispatch {
            src: resolved_view,
            dst: &history_view,
            extent: [vp_width, vp_height],
            format: wgpu::TextureFormat::Rgba16Float,
            shader_source: include_str!(concat!(
                env!("OUT_DIR"),
                "/shaders/post/ssr_history_copy.wgsl"
            )),
        },
    );

    // This frame's depth -> prev_depth (R32Float, full-res), reusing the SSAO
    // R32 copy shader.
    if let Some(depth_view) = depth_view {
        let prev_depth_view = prev_depth.create_view(&wgpu::TextureViewDescriptor::default());
        run_texture_copy(
            device,
            pass,
            TextureCopyDispatch {
                src: depth_view,
                dst: &prev_depth_view,
                extent: [vp_width, vp_height],
                format: wgpu::TextureFormat::R32Float,
                shader_source: include_str!(concat!(
                    env!("OUT_DIR"),
                    "/shaders/post/ssao_history_copy.wgsl"
                )),
            },
        );
    }

    state.record_history(view_proj);
}

#[cfg(test)]
mod tests;
