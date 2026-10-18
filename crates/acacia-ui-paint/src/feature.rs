use std::collections::HashMap;
use std::sync::Arc;

#[cfg(feature = "dimension-2d")]
use acacia_ecs::GlobalTransform2D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::GlobalTransform3D;
use acacia_ecs::Resource;
use acacia_ecs::World;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::{
    CurrentRenderCamera, CurrentRenderView, RenderTargetSettings, RenderViewSpace,
};
use acacia_window::{CurrentRenderWindow, PRIMARY_WINDOW_ID};
use glam::{Mat4, Vec4};
#[cfg(feature = "dimension-2d")]
use glam::{Quat, Vec3};

use crate::batch::{
    BatchKind, UiBatch, UiCanvasDrawEntry, UiDrawList, UiOverlayDrawList, UiScreenCameraDrawList,
    UiWorldSpaceDrawList,
};
use crate::gpu_buffers::{orthographic_2d, screen_rect_orthographic_2d, UiGpuBuffers};
use crate::instance::{UiCompositeUniform, UiImageSampler, UiImageSource};
use crate::layer::{
    ui_canvas_steps, ui_layer_plan, ui_layer_steps, UiFilterPass, UiLayerId, UiLayerPlan,
    UiLayerStep,
};
use crate::pipeline::{UiPipelineRes, UiPipelines};
use crate::upload::ui_frame_layer_plans;
mod stencil;
use stencil::{batch_pipeline, UiStencilCut};

/// Editor authoring mode for screen-space UI.
///
/// When present, the editor Viewport maps screen-space overlay and camera UI
/// into authored game/camera preview rects. Runtime render paths keep exact
/// target behavior.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiScreenCameraAuthoringTarget {
    pub rect: [i32; 4],
    pub target_size: [u32; 2],
    pub target_scale_factor: f32,
}

impl UiScreenCameraAuthoringTarget {
    pub fn new(rect: [i32; 4], target_size: [u32; 2], target_scale_factor: f32) -> Self {
        Self {
            rect,
            target_size: [target_size[0].max(1), target_size[1].max(1)],
            target_scale_factor: target_scale_factor.max(0.0001),
        }
    }

    pub fn logical_target_size(self) -> (f32, f32) {
        let scale = self.target_scale_factor.max(0.0001);
        (
            (self.target_size[0] as f32 / scale).max(1.0),
            (self.target_size[1] as f32 / scale).max(1.0),
        )
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct UiScreenCameraAuthoringPreview {
    pub main_target: Option<UiScreenCameraAuthoringTarget>,
    pub camera_targets: HashMap<acacia_core::Entity, UiScreenCameraAuthoringTarget>,
}

impl UiScreenCameraAuthoringPreview {
    pub fn is_active(&self) -> bool {
        self.main_target.is_some() || !self.camera_targets.is_empty()
    }

    pub fn clear_targets(&mut self) {
        self.main_target = None;
        self.camera_targets.clear();
    }

    pub fn set_main_target(
        &mut self,
        entity: acacia_core::Entity,
        rect: [i32; 4],
        target_size: [u32; 2],
        target_scale_factor: f32,
    ) {
        let target = UiScreenCameraAuthoringTarget::new(rect, target_size, target_scale_factor);
        self.main_target = Some(target);
        self.camera_targets.insert(entity, target);
    }

    pub fn target_for(
        &self,
        target_camera: Option<acacia_core::Entity>,
    ) -> Option<UiScreenCameraAuthoringTarget> {
        target_camera
            .and_then(|entity| self.camera_targets.get(&entity).copied())
            .or(self.main_target)
    }
}

impl Resource for UiScreenCameraAuthoringPreview {}

mod backdrop;
mod layer;
pub(crate) mod render;
mod scissor;

use layer::{add_ui_layer_passes, composite_ui_layer, CompositeTarget, UiLayerCompositeInput};
use render::{
    current_render_window, entry_targets_render_window, projected_canvas_is_stable,
    record_transform_views, render_target_size, render_ui_batches, render_ui_entries,
    screen_camera_entry_targets_current_camera, world_canvas_matrix, UiBatchRenderInput,
    UiEntryRenderInput,
};

pub struct UiOverlayFeature;

pub struct UiOverlayTargetFeature {
    target: &'static str,
}

impl UiOverlayTargetFeature {
    pub fn new(target: &'static str) -> Self {
        Self { target }
    }
}

impl RenderFeature for UiOverlayFeature {
    fn id(&self) -> &'static str {
        "acacia::ui_overlay"
    }

    fn name(&self) -> &str {
        "UI Overlay"
    }

    fn description(&self) -> &str {
        "Screen-space UI rendering overlay"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ldr".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ldr".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        build_ui_overlay_pass("ldr", graph, world);
    }
}

impl RenderFeature for UiOverlayTargetFeature {
    fn id(&self) -> &'static str {
        "acacia::ui_overlay"
    }

    fn name(&self) -> &str {
        "UI Overlay"
    }

    fn description(&self) -> &str {
        "Screen-space UI rendering overlay"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(self.target.into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(self.target.into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        build_ui_overlay_pass(self.target, graph, world);
    }
}

/// The format of the target a UI pass draws into: the frame target's for the
/// graph output, else the LDR format.
pub(crate) fn ui_target_format(world: &World, target: &str) -> acacia_gpu::api::TextureFormat {
    let frame_format = if target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
        world
            .get_resource::<acacia_render::FrameTarget>()
            .map(|target| target.format)
    } else {
        None
    };
    frame_format.unwrap_or_else(|| {
        world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default()
            .ldr_format
    })
}

fn build_ui_overlay_pass(target: &'static str, graph: &mut RenderGraph, world: &World) {
    let format = ui_target_format(world, target);

    // Worked out before the passes are added, and shared by all of them, so a
    // surface is written by the pass that owns it and read by the pass that
    // composites it -- never one without the other.
    let plans = Arc::new(ui_frame_layer_plans(world));
    let entries = world
        .get_resource::<UiOverlayDrawList>()
        .map(|list| list.entries.clone())
        .unwrap_or_default();
    let Some(draw_list) = world.get_resource::<UiDrawList>() else {
        return;
    };
    // Each window's graph is built on its own, with only the canvases it shows.
    let render_window = current_render_window(world);
    for entry in entries
        .into_iter()
        .filter(|entry| entry_targets_render_window(entry, render_window))
    {
        let canvas = entry.id();
        let plans = Arc::clone(&plans);
        add_ui_layer_passes(
            target,
            target,
            format,
            graph,
            &plans,
            &draw_list.layers,
            &entry,
        );
        let top_level: Vec<String> = plans
            .iter()
            .filter(|plan| plan.parent == UiLayerId::ROOT && plan.canvas == canvas)
            .map(|plan| layer::ui_layer_result_name(target, plan))
            .collect();

        graph.add_pass("ui_overlay", |b| {
            b.read(target);
            for surface in top_level {
                b.read(&surface);
            }
            b.write_color(target, format);
            b.write_depth(
                &format!("ui_stencil_{target}"),
                crate::pipeline::UI_STENCIL_FORMAT,
            );
            b.set_stencil(acacia_render::pass::StencilPassConfig {
                load: acacia_gpu::LoadOp::Clear(0),
                store: acacia_gpu::StoreOp::Discard,
            });
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(pipelines) = world.get_resource::<UiPipelines>() else {
                    return;
                };
                let Some(pipeline_res) = pipelines.for_format(format) else {
                    return;
                };
                let Some(draw_list) = world.get_resource::<UiDrawList>() else {
                    return;
                };
                let Some(overlay_list) = world.get_resource::<UiOverlayDrawList>() else {
                    return;
                };
                let Some(gpu_buffers) = world.get_resource::<UiGpuBuffers>() else {
                    return;
                };
                if overlay_list.entries.is_empty() {
                    return;
                }
                let render_window = current_render_window(world);
                let Some(target_size) = render_target_size(res, target) else {
                    return;
                };
                render_ui_entries(
                    ctx.pass(),
                    &overlay_list.entries,
                    UiEntryRenderInput {
                        draw_list: &draw_list,
                        pipeline_res,
                        gpu_buffers: &gpu_buffers,
                        target_size: Some(target_size),
                        depth_attachment: false,
                        stencil: true,
                        plans: &plans,
                    },
                    |entry| {
                        entry.id() == canvas && entry_targets_render_window(entry, render_window)
                    },
                    |_| false,
                    |pass, layer, base, _, view_base, viewport| {
                        composite_ui_layer(
                            pass,
                            res,
                            layer,
                            UiLayerCompositeInput {
                                pipeline_res,
                                gpu_buffers: &gpu_buffers,
                                clips: &draw_list.clips,
                                target,
                                plans: &plans,
                                base,
                                attachment: CompositeTarget::Stencil {
                                    stop: crate::ClipId::ROOT,
                                    view_base,
                                    size: target_size,
                                    viewport,
                                },
                            },
                        );
                    },
                );
            });
        });
    }
}

// ---------------------------------------------------------------------------
// ScreenSpaceCamera: render UI into the camera's viewport with depth testing
// ---------------------------------------------------------------------------

pub struct UiScreenCameraFeature;

impl RenderFeature for UiScreenCameraFeature {
    fn id(&self) -> &'static str {
        "acacia::ui_screen_camera"
    }

    fn name(&self) -> &str {
        "UI Screen Camera"
    }

    fn description(&self) -> &str {
        "Screen-space UI rendered into a camera's viewport with depth testing"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("ldr".into()),
            PipelineSlot::Depth("depth".into()),
        ]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ldr".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let ldr_format = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default()
            .ldr_format;

        let plans = Arc::new(ui_frame_layer_plans(world));
        let entries = world
            .get_resource::<UiScreenCameraDrawList>()
            .map(|list| list.entries.clone())
            .unwrap_or_default();
        let Some(draw_list) = world.get_resource::<UiDrawList>() else {
            return;
        };
        for entry in entries {
            let canvas = entry.id();
            let plans = Arc::clone(&plans);
            add_ui_layer_passes(
                "camera",
                "ldr",
                ldr_format,
                graph,
                &plans,
                &draw_list.layers,
                &entry,
            );
            graph.add_pass("ui_screen_camera", |b| {
                for plan in plans
                    .iter()
                    .filter(|plan| plan.parent == UiLayerId::ROOT && plan.canvas == canvas)
                {
                    b.read(&layer::ui_layer_result_name("camera", plan));
                }
                b.read("ldr");
                b.read_depth("depth");
                b.write_color("ldr", ldr_format);
                b.set_execute_with_world(move |ctx, world, res| {
                    let Some(pipelines) = world.get_resource::<UiPipelines>() else {
                        return;
                    };
                    let Some(pipeline_res) = pipelines.for_format(ldr_format) else {
                        return;
                    };
                    let Some(draw_list) = world.get_resource::<UiDrawList>() else {
                        return;
                    };
                    let Some(camera_list) = world.get_resource::<UiScreenCameraDrawList>() else {
                        return;
                    };
                    let Some(gpu_buffers) = world.get_resource::<UiGpuBuffers>() else {
                        return;
                    };
                    if camera_list.entries.is_empty() {
                        return;
                    }
                    let current_camera = world.get_resource::<acacia_render::CurrentRenderCamera>();
                    let render_window = current_render_window(world);
                    let Some(target_size) = render_target_size(res, "ldr") else {
                        return;
                    };
                    let current_view = world.get_resource::<CurrentRenderView>();
                    let authoring_preview = world
                        .get_resource::<UiScreenCameraAuthoringPreview>()
                        .is_some_and(|preview| preview.is_active());
                    render_ui_entries(
                        ctx.pass(),
                        &camera_list.entries,
                        UiEntryRenderInput {
                            draw_list: &draw_list,
                            pipeline_res,
                            gpu_buffers: &gpu_buffers,
                            target_size: Some(target_size),
                            depth_attachment: true,
                            stencil: false,
                            plans: &plans,
                        },
                        |entry| {
                            entry.id() == canvas
                                && entry_targets_render_window(entry, render_window)
                                && screen_camera_entry_targets_current_camera(
                                    entry,
                                    current_camera.as_deref(),
                                    current_view.as_deref(),
                                    authoring_preview,
                                )
                        },
                        |entry| entry.depth_test,
                        |pass, layer, base, test, _, _| {
                            composite_ui_layer(
                                pass,
                                res,
                                layer,
                                UiLayerCompositeInput {
                                    pipeline_res,
                                    gpu_buffers: &gpu_buffers,
                                    clips: &draw_list.clips,
                                    target: "camera",
                                    plans: &plans,
                                    base,
                                    attachment: CompositeTarget::Depth {
                                        test,
                                        attached: true,
                                    },
                                },
                            );
                        },
                    );
                });
            });
        }
    }
}

mod world;
pub use world::UiWorldSpaceFeature;

#[cfg(test)]
#[path = "tests/feature/mod.rs"]
mod tests;
