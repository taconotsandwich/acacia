use std::collections::HashMap;
use std::sync::Arc;

use acacia_ecs::RenderLayers;
use acacia_render::CameraViewportPixels;

use super::*;

/// Prepared world-space UI layer passes and draw entries for one view.
#[derive(Clone)]
pub struct PreparedWorldUI {
    pub plans: Arc<Vec<UILayerPlan>>,
    pub entries: Vec<UICanvasDrawEntry>,
}

impl PreparedWorldUI {
    /// Declare reads of every prepared root layer surface on `builder` and
    /// return the graph handles needed to composite them during execution.
    pub fn declare_reads(&self, builder: &mut acacia_render::builder::PassBuilder<'_>) -> UILayerHandles {
        let mut handles = HashMap::new();
        for entry in &self.entries {
            let canvas = entry.id();
            let entry_handles = layer::declare_layer_reads(
                builder,
                "world",
                self.plans
                    .iter()
                    .filter(|plan| plan.parent == UILayerId::ROOT && plan.canvas == canvas),
            );
            handles.extend(entry_handles.into_iter());
        }
        UILayerHandles::from_map(handles)
    }
}

/// Collect world-space UI entries visible to the active camera, declare their
/// offscreen layer passes on `graph`, and return the prepared entries and plans.
pub fn prepare_world_ui_passes(
    graph: &mut RhiRenderGraph,
    world: &World,
    target: &str,
    format: acacia_rhi::TextureFormat,
) -> Option<PreparedWorldUI> {
    let plans = Arc::new(ui_frame_layer_plans(world));
    let culling_mask = world
        .get_resource::<CurrentRenderCamera>()
        .map_or(u32::MAX, |camera| camera.culling_mask);
    let entries = world
        .get_resource::<UIWorldSpaceDrawList>()
        .map(|list| {
            list.entries
                .iter()
                .filter(|entry| {
                    world
                        .get_component::<RenderLayers>(entry.entity)
                        .map_or(RenderLayers::DEFAULT, |layers| *layers)
                        .intersects(culling_mask)
                })
                .cloned()
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if entries.is_empty() {
        return None;
    }
    let draw_list = world.get_resource::<UIDrawList>()?;
    for entry in &entries {
        let canvas = entry.id();
        let entry_plans = Arc::new(
            plans
                .iter()
                .filter(|plan| plan.canvas == canvas)
                .cloned()
                .collect::<Vec<_>>(),
        );
        add_ui_layer_passes(
            "world",
            target,
            format,
            ScreenRectSpace::NativeOutput,
            graph,
            &entry_plans,
            &draw_list.layers,
            entry,
        );
    }
    Some(PreparedWorldUI { plans, entries })
}

/// Record one world-space UI canvas or `TextRenderer` entry onto an active
/// render pass whose viewport has been resolved for the current view.
#[allow(clippy::too_many_arguments)]
pub fn draw_world_ui_entry(
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    world: &World,
    res: &acacia_render::context::RenderResources<'_>,
    plans: &[UILayerPlan],
    entry: &UICanvasDrawEntry,
    layer_handles: &UILayerHandles,
    format: acacia_rhi::TextureFormat,
    viewport: CameraViewportPixels,
    depth_attachment: bool,
) {
    let Some(current_view) = world.get_resource::<CurrentRenderView>() else {
        return;
    };
    draw_world_ui_entry_in_view(
        pass,
        world,
        &current_view,
        res,
        plans,
        entry,
        layer_handles,
        format,
        viewport,
        depth_attachment,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_world_ui_entry_in_view(
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    world: &World,
    current_view: &CurrentRenderView,
    res: &acacia_render::context::RenderResources<'_>,
    plans: &[UILayerPlan],
    entry: &UICanvasDrawEntry,
    layer_handles: &UILayerHandles,
    format: acacia_rhi::TextureFormat,
    viewport: CameraViewportPixels,
    depth_attachment: bool,
) {
    let Some(pipelines) = world.get_resource::<UIPipelines>() else {
        return;
    };
    let Some(pipeline_res) = pipelines.for_format(format) else {
        return;
    };
    let Some(draw_list) = world.get_resource::<UIDrawList>() else {
        return;
    };
    let Some(gpu_buffers) = world.get_resource::<UIGpuBuffers>() else {
        return;
    };
    if !entry_targets_render_window(entry, current_render_window(world)) {
        return;
    }
    let Some(matrix) = world_canvas_matrix(entry, world, current_view) else {
        return;
    };
    if !projected_canvas_is_stable(entry, matrix, current_view) {
        return;
    }
    let rect = [viewport.x, viewport.y, viewport.width, viewport.height];
    pass.set_viewport(
        viewport.x as f32,
        viewport.y as f32,
        viewport.width as f32,
        viewport.height as f32,
        0.0,
        1.0,
    );
    let view_index = entry.view_index as usize;
    let matrix_cols = matrix.to_cols_array();
    gpu_buffers.record_view_matrix_at(pass, view_index, &matrix_cols);
    let start = entry.batch_start.min(draw_list.batches.len());
    let end = start.saturating_add(entry.batch_count).min(draw_list.batches.len());
    record_transform_views(
        pass,
        &gpu_buffers,
        &draw_list.batches[start..end],
        view_index,
        &matrix_cols,
    );
    let depth_test = entry.depth_test && depth_attachment;
    for step in ui_canvas_steps(&draw_list.layers, plans, start..end, entry.id()) {
        match step {
            UILayerStep::Composite(layer) => {
                pass.set_scissor_rect(viewport.x, viewport.y, viewport.width, viewport.height);
                composite_ui_layer(
                    pass,
                    res,
                    layer,
                    UILayerCompositeInput {
                        pipeline_res,
                        gpu_buffers: &gpu_buffers,
                        clips: &draw_list.clips,
                        layer_handles,
                        plans,
                        base: &matrix_cols,
                        attachment: CompositeTarget::Depth {
                            test: entry.depth_test,
                            attached: depth_attachment,
                        },
                    },
                );
            }
            UILayerStep::Batches(range) => render_ui_batches(
                pass,
                &draw_list.batches[range],
                UIBatchRenderInput {
                    clips: &draw_list.clips,
                    pipeline_res,
                    gpu_buffers: &gpu_buffers,
                    view_base: view_index,
                    depth_test,
                    depth_attachment,
                    stencil: false,
                    target_rect: Some([
                        viewport.x as f32,
                        viewport.y as f32,
                        viewport.width as f32,
                        viewport.height as f32,
                    ]),
                    render_target: Some(rect),
                    layout_size: entry.layout_size,
                    clip_origin: [0.0, 0.0],
                    clip_stop: crate::ClipId::ROOT,
                    clip_scale: [1.0; 2],
                },
            ),
        }
    }
}

/// World UI and text share a layer after scene geometry. A pure 2D target
/// carries no scene depth; a 3D target may test against its depth attachment.
pub struct AcaciaUIWorldSpaceFeature {
    target: &'static str,
    depth_attachment: bool,
}

impl AcaciaUIWorldSpaceFeature {
    pub fn new(target: &'static str, depth_attachment: bool) -> Self {
        Self {
            target,
            depth_attachment,
        }
    }
}

impl Default for AcaciaUIWorldSpaceFeature {
    fn default() -> Self {
        Self::new("ldr", true)
    }
}

impl AcaciaRenderFeature for AcaciaUIWorldSpaceFeature {
    fn id(&self) -> &'static str {
        "acacia::ui_world_space"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(ui_event(self.target))
    }

    fn order(&self) -> i32 {
        0
    }

    fn name(&self) -> &str {
        "UI World Space"
    }

    fn description(&self) -> &str {
        "World-space UI rendered into the visible Acacia render pipeline"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let target = self.target;
            let native = graph.native_output_rect();
            let output_upscale = (target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT).then(|| graph.output_upscale());
            let depth_attachment = self.depth_attachment;
            let ldr_format = ui_target_format(world, target);
            let prepared_ui = if graph.is_world_ui_interleaved() {
                None
            } else {
                prepare_world_ui_passes(graph, world, target, ldr_format)
            };
            let text_entries = if graph.is_world_text_interleaved() {
                Vec::new()
            } else {
                let entries = acacia_render::collect_visible_world_text_entries(world);
                if !entries.is_empty() {
                    graph.mark_world_text_interleaved();
                }
                entries
            };
            enum WorldItem {
                Ui(UICanvasDrawEntry, Arc<Vec<UILayerPlan>>),
                Text(acacia_render::WorldTextDrawEntry),
            }
            let mut items = Vec::new();
            if let Some(prepared) = prepared_ui {
                for entry in prepared.entries {
                    items.push((
                        entry.sort_layer,
                        entry.sort_order,
                        WorldItem::Ui(entry, Arc::clone(&prepared.plans)),
                    ));
                }
            }
            for entry in text_entries {
                items.push((entry.sort_layer, entry.sort_order, WorldItem::Text(entry)));
            }
            if items.is_empty() {
                return;
            }
            items.sort_by_key(|(layer, order, _)| (*layer, *order));
            let output_import = graph.imported_texture(acacia_render::FRAME_TARGET_GRAPH_OUTPUT);
            for (_, _, item) in items {
                match item {
                    WorldItem::Ui(entry, plans) => {
                        let canvas = entry.id();
                        graph.add_pass("ui_world_space", |b| {
                            let layer_handles = layer::declare_layer_reads(
                                b,
                                "world",
                                plans
                                    .iter()
                                    .filter(|plan| plan.parent == UILayerId::ROOT && plan.canvas == canvas),
                            );
                            b.read(target);
                            if depth_attachment {
                                b.read_depth("depth");
                            }
                            let target_id = b.write_color(target, ldr_format);
                            b.set_execute_with_world(move |ctx, world, res| {
                                let Some(current_view) = world.get_resource::<CurrentRenderView>() else {
                                    return;
                                };
                                let view = match output_upscale {
                                    Some(upscale) => current_view.cropped_to_output(upscale),
                                    None => *current_view,
                                };
                                let Some((width, height)) = render_target_size(res, target_id) else {
                                    return;
                                };
                                let mut viewports = HashMap::new();
                                acacia_render::collect_camera_viewports(world, &mut viewports);
                                let (output_width, output_height) = output_import
                                    .and_then(|handle| res.textures.texture(handle).ok())
                                    .map(|t| (t.width(), t.height()))
                                    .unwrap_or((width, height));
                                let camera = view
                                    .entity
                                    .and_then(|entity| viewports.get(&entity).copied())
                                    .map(|viewport| {
                                        acacia_render::engine::viewport_pixel_rect(
                                            viewport,
                                            output_width,
                                            output_height,
                                        )
                                    })
                                    .unwrap_or(CameraViewportPixels {
                                        x: native.0,
                                        y: native.1,
                                        width: native.2,
                                        height: native.3,
                                    });
                                let intermediate =
                                    (target != acacia_render::FRAME_TARGET_GRAPH_OUTPUT).then_some((width, height));
                                let Some(viewport) = acacia_render::camera_pass_rect(camera, native, intermediate)
                                else {
                                    return;
                                };
                                draw_world_ui_entry_in_view(
                                    ctx.pass(),
                                    world,
                                    &view,
                                    res,
                                    &plans,
                                    &entry,
                                    &layer_handles,
                                    ldr_format,
                                    viewport,
                                    depth_attachment,
                                );
                            });
                        });
                    }
                    WorldItem::Text(entry) => {
                        graph.add_pass("ui_world_space", |b| {
                            b.read(target);
                            if depth_attachment {
                                b.read_depth("depth");
                            }
                            let target_id = b.write_color(target, ldr_format);
                            b.set_execute_with_world(move |ctx, world, res| {
                                let Some(current_view) = world.get_resource::<CurrentRenderView>() else {
                                    return;
                                };
                                let view = match output_upscale {
                                    Some(upscale) => current_view.cropped_to_output(upscale),
                                    None => *current_view,
                                };
                                let Some((width, height)) = render_target_size(res, target_id) else {
                                    return;
                                };
                                let mut viewports = HashMap::new();
                                acacia_render::collect_camera_viewports(world, &mut viewports);
                                let (output_width, output_height) = output_import
                                    .and_then(|handle| res.textures.texture(handle).ok())
                                    .map(|t| (t.width(), t.height()))
                                    .unwrap_or((width, height));
                                let camera = view
                                    .entity
                                    .and_then(|entity| viewports.get(&entity).copied())
                                    .map(|viewport| {
                                        acacia_render::engine::viewport_pixel_rect(
                                            viewport,
                                            output_width,
                                            output_height,
                                        )
                                    })
                                    .unwrap_or(CameraViewportPixels {
                                        x: native.0,
                                        y: native.1,
                                        width: native.2,
                                        height: native.3,
                                    });
                                let intermediate =
                                    (target != acacia_render::FRAME_TARGET_GRAPH_OUTPUT).then_some((width, height));
                                let Some(viewport) = acacia_render::camera_pass_rect(camera, native, intermediate)
                                else {
                                    return;
                                };
                                acacia_render::draw_world_text_entry_in_view(
                                    ctx.pass(),
                                    world,
                                    &view,
                                    &entry,
                                    ldr_format,
                                    viewport,
                                    depth_attachment,
                                );
                            });
                        });
                    }
                }
            }
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaUIWorldSpaceFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        let mut slots = vec![PipelineSlot::Color(self.target.into())];
        if self.depth_attachment {
            slots.push(PipelineSlot::Depth("depth".into()));
        }
        slots
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(self.target.into())]
    }
}
