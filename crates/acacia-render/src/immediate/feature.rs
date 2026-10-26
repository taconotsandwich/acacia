use acacia_ecs::World;
use acacia_gpu::Color;

use crate::camera::{CurrentRenderCameraOutput, CurrentRenderView, RenderViewSpace};
use crate::feature::{PipelineSlot, RenderFeature};
use crate::frame_target::FRAME_TARGET_GRAPH_OUTPUT;
use crate::graph::RenderGraph;
use crate::reactive::{REACTIVE, REACTIVE_FORMAT};
use crate::target_settings::RenderTargetSettings;

use super::gpu::ImmediatePipelineKey;
use super::{ImmediateDrawGpu, ImmediateDrawLayer, ImmediateDrawQueue, ImmediatePrimitiveBatch};

pub(super) fn depth_batch_for_camera(world: &World) -> Option<ImmediatePrimitiveBatch> {
    let queue = world.get_resource::<ImmediateDrawQueue>()?;
    let batch = queue.batch(ImmediateDrawLayer::DepthTested);
    // Immediate draws are display-referred, written as authored.
    (!batch.is_empty()).then(|| batch.clone())
}

/// Draws the depth-tested immediate primitives into `hdr`. They draw
/// without the view's jitter, and in a jittered view they mark what they
/// cover in [`REACTIVE`], so the resolve takes them from the current frame
/// rather than smearing them over the history.
pub struct ImmediateDepthFeature;

impl RenderFeature for ImmediateDepthFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::immediate_depth"
    }

    fn name(&self) -> &str {
        "Immediate Depth"
    }

    fn description(&self) -> &str {
        "Depth-tested world-space debug primitives"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("hdr".into()),
            PipelineSlot::Depth("depth".into()),
        ]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        if !world
            .get_resource::<CurrentRenderView>()
            .is_some_and(|view| view.space == RenderViewSpace::World3D)
        {
            return;
        }
        let Some(view_projection) = world_view_projection(world) else {
            return;
        };
        let Some(batch) = depth_batch_for_camera(world) else {
            return;
        };
        let scene = graph.scene_color().to_owned();
        if !graph.has_resource(&scene) || !graph.has_resource("depth") {
            return;
        }
        let target_settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default();
        let reactive = world
            .get_resource::<CurrentRenderCameraOutput>()
            .is_some_and(|output| output.jitters);
        let key = ImmediatePipelineKey {
            color_format: target_settings.hdr_format,
            depth_format: Some(target_settings.depth_format),
            sample_count: graph.sample_count(),
            reactive,
        };

        graph.add_pass("immediate_depth", |builder| {
            builder.write_color(&scene, target_settings.hdr_format);
            if reactive {
                builder.write_color_with_clear(REACTIVE, REACTIVE_FORMAT, Color::TRANSPARENT);
            }
            builder.read_depth("depth");
            builder.set_execute_with_world(move |context, world, resources| {
                let Some(gpu_draw) = world.get_resource::<ImmediateDrawGpu>() else {
                    return;
                };
                gpu_draw.draw(
                    context.pass(),
                    resources.gpu,
                    key,
                    view_projection,
                    ImmediateDrawLayer::DepthTested,
                    &batch,
                );
            });
        });
    }
}

pub struct ImmediateOverlayFeature;

impl RenderFeature for ImmediateOverlayFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::immediate_overlay"
    }

    fn name(&self) -> &str {
        "Immediate Overlay"
    }

    fn description(&self) -> &str {
        "World-space debug primitives drawn without depth testing"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let Some(view_projection) = world_view_projection(world) else {
            return;
        };
        let Some(queue) = world.get_resource::<ImmediateDrawQueue>() else {
            return;
        };
        let batch = queue.batch(ImmediateDrawLayer::Overlay);
        if batch.is_empty() || !graph.has_resource(FRAME_TARGET_GRAPH_OUTPUT) {
            return;
        }
        let batch = batch.clone();
        let viewport = graph.native_output_rect();

        graph.add_pass("immediate_overlay", |builder| {
            builder.write_to(FRAME_TARGET_GRAPH_OUTPUT);
            builder.set_execute_with_world(move |context, world, resources| {
                let Some(gpu_draw) = world.get_resource::<ImmediateDrawGpu>() else {
                    return;
                };
                let Some(target_id) = resources
                    .resource_names
                    .get(FRAME_TARGET_GRAPH_OUTPUT)
                    .copied()
                else {
                    return;
                };
                let Some(target_handle) = resources.allocations.texture_handle(target_id) else {
                    return;
                };
                let Ok(color_format) = resources.textures.format(target_handle) else {
                    return;
                };
                let key = ImmediatePipelineKey {
                    color_format,
                    depth_format: None,
                    sample_count: 1,
                    reactive: false,
                };
                let pass = context.pass();
                pass.set_viewport(
                    viewport.0 as f32,
                    viewport.1 as f32,
                    viewport.2 as f32,
                    viewport.3 as f32,
                    0.0,
                    1.0,
                );
                pass.set_scissor_rect(viewport.0, viewport.1, viewport.2, viewport.3);
                gpu_draw.draw(
                    pass,
                    resources.gpu,
                    key,
                    view_projection,
                    ImmediateDrawLayer::Overlay,
                    &batch,
                );
            });
        });
    }
}

/// The view's projection without its jitter: immediate primitives hold
/// still on screen whatever the frame's jitter.
pub(super) fn world_view_projection(world: &World) -> Option<[[f32; 4]; 4]> {
    world
        .get_resource::<CurrentRenderView>()
        .map(|view| view.unjittered_view_projection.to_cols_array_2d())
}
