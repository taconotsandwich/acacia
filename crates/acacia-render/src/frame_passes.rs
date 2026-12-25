//! The frame graph: the passes of a frame that come before all of its
//! outputs, built from [`AcaciaRenderFeature::build_frame`](crate::AcaciaRenderFeature::build_frame).

use acacia_ecs::{Resource, World};

use crate::camera::CameraViewport;
use crate::driver::{configure_graph_extents, execute_graph};
use crate::frame_target::FrameTarget;
use crate::graph::RhiRenderGraph;
use crate::pipeline::{AcaciaRenderer, CameraRenderers};
use crate::target_settings::RenderTargetSettings;

/// The frame graph, kept from one frame to the next so its compiled form
/// carries over.
pub(crate) struct FrameRenderGraph(RhiRenderGraph);

impl Resource for FrameRenderGraph {}

impl Default for FrameRenderGraph {
    fn default() -> Self {
        Self(RhiRenderGraph::frame_scoped(1, 1))
    }
}

impl FrameRenderGraph {
    #[cfg(test)]
    pub(crate) fn graph(&self) -> &RhiRenderGraph {
        &self.0
    }
}

fn for_each_frame_pipeline(world: &World, live: &AcaciaRenderer, mut visit: impl FnMut(&AcaciaRenderer)) {
    visit(live);
    if let Some(renderers) = world.get_resource::<CameraRenderers>() {
        for pipeline in renderers.renderers() {
            visit(pipeline);
        }
    }
}

/// Whether the same live, authored or camera-kind traversal will build this
/// frame feature. Capture/output filters do not suppress shared frame work.
pub fn frame_schedules_feature(world: &World, id: &str) -> bool {
    let Some(live) = world.get_resource::<AcaciaRenderer>() else {
        return false;
    };
    let mut scheduled = false;
    for_each_frame_pipeline(world, &live, |pipeline| {
        scheduled |= pipeline.schedules_frame_feature(id);
    });
    scheduled
}

/// Build the frame passes of the live pipeline, then of each camera
/// renderer's and camera kind's pipeline, and run them. Of the features
/// with one id, the first builds its frame passes.
pub(crate) fn run_frame_passes(world: &mut World, frame_target: &FrameTarget, target_settings: &RenderTargetSettings) {
    let mut frame_graph = world.remove_resource::<FrameRenderGraph>().unwrap_or_default();
    let graph = &mut frame_graph.0;
    graph.clear();
    let (width, height) = (frame_target.width.max(1), frame_target.height.max(1));
    configure_graph_extents(
        graph,
        crate::engine::viewport_pixel_rect(CameraViewport::FULL, width, height),
        target_settings,
        crate::target_settings::device_max_dimension(world),
    );
    graph.set_sample_count(1);
    graph.set_color_load();
    graph.set_depth_clear(true);

    {
        let world: &World = world;
        let mut built = Vec::new();
        let live = world.resource::<AcaciaRenderer>();
        for_each_frame_pipeline(world, &live, |pipeline| {
            pipeline.build_frame_graph(graph, world, &mut built);
        });
    }
    if graph.pass_count() > 0
        && let Err(error) = execute_graph(graph, world)
    {
        tracing::error!("render graph execution failed: {error}");
        frame_target.record_render_failure(Box::new(error));
    }
    world.insert_resource(frame_graph);
}
