use std::collections::HashMap;
use std::sync::Arc;

use acacia_ecs::Resource;
use acacia_ecs::World;
use acacia_render::RenderPassEvent;
use acacia_render::engine::RhiRenderGraph;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};
use acacia_render::{CurrentRenderCamera, CurrentRenderView, RenderTargetSettings, RenderViewSpace};
use acacia_window::{CurrentRenderWindow, PRIMARY_WINDOW_ID};
use glam::{Mat4, Vec4};

use crate::batch::{
    BatchKind, UIBatch, UICanvasDrawEntry, UIDrawList, UIOverlayDrawList, UIScreenCameraDrawList, UIWorldSpaceDrawList,
};
use crate::gpu_buffers::{UIGpuBuffers, orthographic_2d, screen_rect_orthographic_2d};
use crate::instance::UICompositeUniform;
use crate::layer::{
    UIEffectPass, UILayerComposite, UILayerId, UILayerPlan, UILayerStep, ui_canvas_steps, ui_layer_plan, ui_layer_steps,
};
use crate::pipeline::{UIPipelineRes, UIPipelines};
use crate::upload::ui_frame_layer_plans;
mod stencil;
use stencil::{UIStencilCut, batch_pipeline};

/// Editor authoring mode for screen-space UI.
///
/// When present, the editor Viewport maps screen-space overlay and camera UI
/// into authored game/camera preview rects. Runtime render paths keep exact
/// target behavior.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UIScreenCameraAuthoringTarget {
    pub rect: [i32; 4],
    pub target_size: [u32; 2],
    pub target_scale_factor: f32,
}

impl UIScreenCameraAuthoringTarget {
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
pub struct UIScreenCameraAuthoringPreview {
    pub main_target: Option<UIScreenCameraAuthoringTarget>,
    pub camera_targets: HashMap<acacia_core::Entity, UIScreenCameraAuthoringTarget>,
}

impl UIScreenCameraAuthoringPreview {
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
        let target = UIScreenCameraAuthoringTarget::new(rect, target_size, target_scale_factor);
        self.main_target = Some(target);
        self.camera_targets.insert(entity, target);
    }

    pub fn target_for(&self, target_camera: Option<acacia_core::Entity>) -> Option<UIScreenCameraAuthoringTarget> {
        target_camera
            .and_then(|entity| self.camera_targets.get(&entity).copied())
            .or(self.main_target)
    }
}

impl Resource for UIScreenCameraAuthoringPreview {}

mod backdrop;
mod layer;
pub(crate) mod render;
mod scissor;

use layer::{CompositeTarget, UILayerCompositeInput, add_ui_layer_passes, composite_ui_layer, declare_layer_reads};
use render::{
    ScreenRectSpace, UIBatchRenderInput, UIEntryRenderInput, current_render_window, entry_targets_render_window,
    projected_canvas_is_stable, record_transform_views, render_target_size, render_ui_batches, render_ui_entries,
    screen_camera_entry_targets_current_camera, world_canvas_matrix,
};

/// Screen-space UI, drawn once per frame, in the output its render system
/// plans, so it draws over the cameras that render before it.
pub struct AcaciaUIOverlayFeature;

/// [`AcaciaUIOverlayFeature`] into `target` rather than the LDR target.
pub struct AcaciaUIOverlayTargetFeature {
    target: &'static str,
}

impl AcaciaUIOverlayTargetFeature {
    pub fn new(target: &'static str) -> Self {
        Self { target }
    }
}

impl AcaciaRenderFeature for AcaciaUIOverlayFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::ui_overlay"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::UI)
    }

    fn order(&self) -> i32 {
        200
    }

    fn name(&self) -> &str {
        "UI Overlay"
    }

    fn description(&self) -> &str {
        "Screen-space UI rendering overlay"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            build_ui_overlay_pass("ldr", graph, world);
        });
    }

    fn draws_once_per_frame(&self) -> bool {
        true
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaUIOverlayFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ldr".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("ldr".into())]
    }
}

impl AcaciaRenderFeature for AcaciaUIOverlayTargetFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::ui_overlay"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(ui_event(self.target))
    }

    fn order(&self) -> i32 {
        200
    }

    fn name(&self) -> &str {
        "UI Overlay"
    }

    fn description(&self) -> &str {
        "Screen-space UI rendering overlay"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            build_ui_overlay_pass(self.target, graph, world);
        });
    }

    fn draws_once_per_frame(&self) -> bool {
        true
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaUIOverlayTargetFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(self.target.into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(self.target.into())]
    }
}

/// The event a UI pass drawing into `target` draws at: among the UI drawn
/// into `ldr` before the composite, or over the finished frame when it draws
/// straight into the graph output.
fn ui_event(target: &str) -> RenderPassEvent {
    if target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
        RenderPassEvent::AfterRendering
    } else {
        RenderPassEvent::UI
    }
}

fn camera_target_format(world: &World) -> Option<acacia_rhi::TextureFormat> {
    let bits = world
        .get_resource::<acacia_render::CurrentRenderCamera>()?
        .target_texture?;
    let handle: acacia_rhi::Handle<acacia_gpu::RuntimeRenderTextureEntry> =
        acacia_rhi::Handle::from_bits(bits).unwrap_or(acacia_rhi::Handle::PLACEHOLDER);
    let targets = world.get_resource::<acacia_gpu::RuntimeRenderTextureRegistry>()?;
    targets
        .get(handle)
        .map(|target| acacia_gpu::engine::texture_format_to_rhi(target.format))
}

/// The format of the target a UI pass draws into: the current output's for
/// the graph output, else the LDR format.
pub(crate) fn ui_target_format(world: &World, target: &str) -> acacia_rhi::TextureFormat {
    let frame_format = if target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
        camera_target_format(world).or_else(|| {
            world
                .get_resource::<acacia_render::FrameTarget>()
                .map(|target| target.format)
        })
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

fn build_ui_overlay_pass(target: &'static str, graph: &mut RhiRenderGraph, world: &World) {
    let format = ui_target_format(world, target);
    let screen_rect_space = ScreenRectSpace::for_target(target, graph);

    // Worked out before the passes are added, and shared by all of them, so a
    // surface is written by the pass that owns it and read by the pass that
    // composites it -- never one without the other.
    let plans = Arc::new(ui_frame_layer_plans(world));
    let entries = world
        .get_resource::<UIOverlayDrawList>()
        .map(|list| list.entries.clone())
        .unwrap_or_default();
    let Some(draw_list) = world.get_resource::<UIDrawList>() else {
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
            screen_rect_space,
            graph,
            &plans,
            &draw_list.layers,
            &entry,
        );

        graph.add_pass("ui_overlay", |b| {
            b.read(target);
            let layer_handles = declare_layer_reads(
                b,
                target,
                plans
                    .iter()
                    .filter(|plan| plan.parent == UILayerId::ROOT && plan.canvas == canvas),
            );
            let target_id = b.write_color(target, format);
            b.write_depth_matching(
                &format!("ui_stencil_{target}"),
                crate::pipeline::UI_STENCIL_FORMAT,
                target,
            );
            b.set_stencil(acacia_render::pass::StencilPassConfig {
                load: acacia_rhi::LoadOp::Clear(0),
                store: acacia_rhi::StoreOp::Discard,
            });
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(pipelines) = world.get_resource::<UIPipelines>() else {
                    return;
                };
                let Some(pipeline_res) = pipelines.for_format(format) else {
                    return;
                };
                let Some(draw_list) = world.get_resource::<UIDrawList>() else {
                    return;
                };
                let Some(overlay_list) = world.get_resource::<UIOverlayDrawList>() else {
                    return;
                };
                let Some(gpu_buffers) = world.get_resource::<UIGpuBuffers>() else {
                    return;
                };
                if overlay_list.entries.is_empty() {
                    return;
                }
                let render_window = current_render_window(world);
                let Some(target_size) = render_target_size(res, target_id) else {
                    return;
                };
                render_ui_entries(
                    ctx.pass(),
                    &overlay_list.entries,
                    UIEntryRenderInput {
                        draw_list: &draw_list,
                        pipeline_res,
                        gpu_buffers: &gpu_buffers,
                        target_size: Some(target_size),
                        screen_rect_space,
                        depth_attachment: false,
                        stencil: true,
                        plans: &plans,
                    },
                    |entry| entry.id() == canvas && entry_targets_render_window(entry, render_window),
                    |_| false,
                    |pass, layer, base, _, view_base, viewport| {
                        composite_ui_layer(
                            pass,
                            res,
                            layer,
                            UILayerCompositeInput {
                                pipeline_res,
                                gpu_buffers: &gpu_buffers,
                                clips: &draw_list.clips,
                                layer_handles: &layer_handles,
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

mod screen_camera;
pub use layer::UILayerHandles;
pub use screen_camera::{AcaciaUIScreenCameraFeature, AcaciaUIScreenCameraTargetFeature};
mod world;
pub use world::{AcaciaUIWorldSpaceFeature, PreparedWorldUI, draw_world_ui_entry, prepare_world_ui_passes};

#[cfg(test)]
#[path = "tests/feature/mod.rs"]
mod tests;
