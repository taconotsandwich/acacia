//! Forward / ForwardPlus depth copy and HiZ history build after opaque draws.

use acacia_post::AcaciaHiZBuildFeature;
use acacia_render::RenderPassEvent;

use crate::opaque_batches::hiz_history::record_hiz_history_copy;

use super::gbuffer_phase2::{add_depth_copy_compute_pass, warm_depth_copy_pipeline};
use super::*;

/// Copies the Forward / ForwardPlus scene depth and updates the per-view HiZ
/// pyramid history after opaque geometry finishes drawing.
#[derive(Default)]
pub(crate) struct AcaciaForwardHiZFeature {
    hiz_build: AcaciaHiZBuildFeature,
}

impl AcaciaRenderFeature for AcaciaForwardHiZFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::forward_hiz_build"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::Opaques)
    }

    fn order(&self) -> i32 {
        200
    }

    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Forward).with(RenderingPath::ForwardPlus)
    }

    fn name(&self) -> &str {
        "Forward HiZ Build"
    }

    fn description(&self) -> &str {
        "Copies forward scene depth and builds the HiZ pyramid history for the next frame"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            if graph.sample_count() > 1
                || graph.has_resource("albedo")
                || graph.has_resource("hiz_pyramid")
                || !graph.has_resource("depth")
            {
                return;
            }
            add_depth_copy_compute_pass(graph, world, "depth_copy_forward");
            acacia_render::engine::run_feature_passes(&self.hiz_build, graph, world);
            if !graph.has_resource("hiz_pyramid") {
                return;
            }
            let vp_width = graph.viewport_width();
            let vp_height = graph.viewport_height();
            graph.add_compute_pass("forward_hiz_history", move |b| {
                let hiz_id = b.read_buffer("hiz_pyramid");
                b.set_side_effect();
                b.set_compute_execute_with_world(move |ctx, world, res| {
                    record_hiz_history_copy(ctx, world, res, hiz_id, vp_width, vp_height);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaForwardHiZFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Depth("depth".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("depth_linear".into()),
            PipelineSlot::Buffer("hiz_pyramid".into()),
        ]
    }

    fn warm(&self, world: &World, path: RenderingPath) -> Result<(), acacia_render::PipelineWarmupError> {
        warm_depth_copy_pipeline(world)?;
        self.hiz_build.warm(world, path)
    }

    fn required_by(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Forward).with(RenderingPath::ForwardPlus)
    }
}
