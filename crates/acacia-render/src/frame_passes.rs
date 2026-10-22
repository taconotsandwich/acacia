//! The frame graph: the passes of a frame that come before all of its
//! outputs, built from [`RenderFeature::build_frame`](crate::RenderFeature::build_frame).

use acacia_ecs::{Resource, World};

use crate::camera::CameraViewport;
use crate::driver::{configure_graph_extents, execute_graph};
use crate::frame_target::FrameTarget;
use crate::graph::RenderGraph;
use crate::pipeline::{CameraRenderers, RenderPipeline};
use crate::target_settings::RenderTargetSettings;

/// The frame graph, kept from one frame to the next so its compiled form
/// carries over.
pub(crate) struct FrameRenderGraph(RenderGraph);

impl Resource for FrameRenderGraph {}

impl Default for FrameRenderGraph {
    fn default() -> Self {
        Self(RenderGraph::frame_scoped(1, 1))
    }
}

impl FrameRenderGraph {
    #[cfg(test)]
    pub(crate) fn graph(&self) -> &RenderGraph {
        &self.0
    }
}

/// Build the frame passes of the live pipeline, then of each camera
/// renderer's and camera kind's pipeline, and run them. Of the features
/// with one id, the first builds its frame passes.
pub(crate) fn run_frame_passes(
    world: &mut World,
    frame_target: &FrameTarget,
    target_settings: &RenderTargetSettings,
) {
    let mut frame_graph = world
        .remove_resource::<FrameRenderGraph>()
        .unwrap_or_default();
    let graph = &mut frame_graph.0;
    graph.clear();
    let (width, height) = (frame_target.width.max(1), frame_target.height.max(1));
    configure_graph_extents(
        graph,
        CameraViewport::FULL.pixel_rect(width, height),
        target_settings,
    );
    graph.set_sample_count(1);
    graph.set_color_load();
    graph.set_depth_clear(true);

    {
        let world: &World = world;
        let mut built = Vec::new();
        world
            .resource::<RenderPipeline>()
            .build_frame_graph(graph, world, &mut built);
        if let Some(renderers) = world.get_resource::<CameraRenderers>() {
            for pipeline in renderers.pipelines() {
                pipeline.build_frame_graph(graph, world, &mut built);
            }
        }
    }
    if graph.pass_count() > 0 {
        if let Err(error) = execute_graph(graph, world) {
            tracing::error!("render graph execution failed: {error}");
            frame_target.record_render_failure(error);
        }
    }
    world.insert_resource(frame_graph);
}
