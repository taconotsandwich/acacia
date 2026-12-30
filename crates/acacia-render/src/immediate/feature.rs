use acacia_ecs::World;
use acacia_gizmos::{GizmoDepthMode, GizmoPrimitiveBatch, GizmoRenderFrame, unpack_depth_mode_tag};
use acacia_rhi::Color;

use crate::camera::{
    CameraViewportPixels, CurrentRenderCamera, CurrentRenderCameraOutput, CurrentRenderView, RenderViewSpace,
};
use crate::feature::{AcaciaRenderFeature, NativeRenderFeature, PipelineSlot, RenderPassEvent};
use crate::frame_target::FRAME_TARGET_GRAPH_OUTPUT;
use crate::reactive::{REACTIVE, REACTIVE_FORMAT};
use crate::render_graph::{RenderGraph, RenderGraphContext};
use crate::target_settings::RenderTargetSettings;
use crate::world_text::{GizmoLabelDrawEntry, WorldTextDrawList, draw_gizmo_label_in_view};

use super::ImmediateDrawGpu;
use super::gpu::{GizmoPassKind, ImmediatePipelineKey, ImmediateStreamSlot};

pub(crate) const IMMEDIATE_OVERLAY_FEATURE_ID: &str = "acacia::immediate_overlay";

fn batch_has_primitives(batch: &GizmoPrimitiveBatch) -> bool {
    !batch.segments.is_empty() || !batch.markers.is_empty() || !batch.triangles.is_empty()
}

pub(super) fn depth_batches_for_camera(world: &World) -> Option<(GizmoPrimitiveBatch, GizmoPrimitiveBatch)> {
    let culling_mask = world
        .get_resource::<CurrentRenderCamera>()
        .map_or(u32::MAX, |cam| cam.culling_mask);

    let mut visible = GizmoPrimitiveBatch::default();
    let mut occluded = GizmoPrimitiveBatch::default();

    if let Some(frame) = world.get_resource::<GizmoRenderFrame>() {
        for seg in &frame.batch_3d.segments {
            if (seg.layer_mask & culling_mask) == 0 {
                continue;
            }
            match unpack_depth_mode_tag(seg.style_flags) {
                0 => visible.segments.push(*seg),
                1 => {
                    visible.segments.push(*seg);
                    occluded.segments.push(*seg);
                }
                _ => {}
            }
        }
        for marker in &frame.batch_3d.markers {
            if (marker.layer_mask & culling_mask) == 0 {
                continue;
            }
            match unpack_depth_mode_tag(marker.style_flags) {
                0 => visible.markers.push(*marker),
                1 => {
                    visible.markers.push(*marker);
                    occluded.markers.push(*marker);
                }
                _ => {}
            }
        }
        for tri in &frame.batch_3d.triangles {
            if (tri.layer_mask & culling_mask) == 0 {
                continue;
            }
            match unpack_depth_mode_tag(tri.style_flags) {
                0 => visible.triangles.push(*tri),
                1 => {
                    visible.triangles.push(*tri);
                    occluded.triangles.push(*tri);
                }
                _ => {}
            }
        }
    }

    (batch_has_primitives(&visible) || batch_has_primitives(&occluded)).then_some((visible, occluded))
}

fn push_filtered_batch(src: &GizmoPrimitiveBatch, culling_mask: u32, include_all: bool, out: &mut GizmoPrimitiveBatch) {
    for seg in &src.segments {
        if (seg.layer_mask & culling_mask) != 0 && (include_all || unpack_depth_mode_tag(seg.style_flags) == 2) {
            out.segments.push(*seg);
        }
    }
    for marker in &src.markers {
        if (marker.layer_mask & culling_mask) != 0 && (include_all || unpack_depth_mode_tag(marker.style_flags) == 2) {
            out.markers.push(*marker);
        }
    }
    for tri in &src.triangles {
        if (tri.layer_mask & culling_mask) != 0 && (include_all || unpack_depth_mode_tag(tri.style_flags) == 2) {
            out.triangles.push(*tri);
        }
    }
}

pub(super) fn overlay_batch_for_camera(world: &World, space: RenderViewSpace) -> Option<GizmoPrimitiveBatch> {
    let culling_mask = world
        .get_resource::<CurrentRenderCamera>()
        .map_or(u32::MAX, |cam| cam.culling_mask);

    let mut out = GizmoPrimitiveBatch::default();
    if let Some(frame) = world.get_resource::<GizmoRenderFrame>() {
        if space == RenderViewSpace::World2D {
            push_filtered_batch(&frame.batch_2d, culling_mask, true, &mut out);
        }
        push_filtered_batch(&frame.batch_3d, culling_mask, false, &mut out);
    }

    batch_has_primitives(&out).then_some(out)
}

pub(super) fn batch_2d_for_mask(world: &World, culling_mask: u32) -> Option<GizmoPrimitiveBatch> {
    let mut out = GizmoPrimitiveBatch::default();
    if let Some(frame) = world.get_resource::<GizmoRenderFrame>() {
        push_filtered_batch(&frame.batch_2d, culling_mask, true, &mut out);
    }
    batch_has_primitives(&out).then_some(out)
}

pub(super) fn overlay_labels_for_camera(world: &World, space: RenderViewSpace) -> Vec<GizmoLabelDrawEntry> {
    let culling_mask = world
        .get_resource::<CurrentRenderCamera>()
        .map_or(u32::MAX, |cam| cam.culling_mask);
    let Some(list) = world.get_resource::<WorldTextDrawList>() else {
        return Vec::new();
    };
    list.gizmo_labels
        .iter()
        .filter(|label| {
            if (label.layer_mask & culling_mask) == 0 {
                return false;
            }
            match space {
                RenderViewSpace::World3D => !label.is_2d,
                RenderViewSpace::World2D => label.is_2d || label.depth_mode == GizmoDepthMode::Overlay,
            }
        })
        .cloned()
        .collect()
}

pub(super) fn labels_2d_for_mask(world: &World, culling_mask: u32) -> Vec<GizmoLabelDrawEntry> {
    let Some(list) = world.get_resource::<WorldTextDrawList>() else {
        return Vec::new();
    };
    list.gizmo_labels
        .iter()
        .filter(|label| label.is_2d && (label.layer_mask & culling_mask) != 0)
        .cloned()
        .collect()
}

/// Draws depth-tested and occluded-silhouette primitives into `hdr` without view jitter.
pub struct AcaciaImmediateDepthFeature;

impl AcaciaRenderFeature for AcaciaImmediateDepthFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::immediate_depth"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterTransparents)
    }

    fn order(&self) -> i32 {
        400
    }

    fn name(&self) -> &str {
        "Immediate Depth"
    }

    fn description(&self) -> &str {
        "Depth-tested and occluded world-space SDF gizmo primitives"
    }

    fn add_passes(&self, graph: &mut RenderGraph, ctx: &RenderGraphContext<'_>) {
        crate::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            if !world
                .get_resource::<CurrentRenderView>()
                .is_some_and(|view| view.space == RenderViewSpace::World3D)
            {
                return;
            }
            let Some(view_projection) = world_view_projection(world) else {
                return;
            };
            let Some((visible, occluded)) = depth_batches_for_camera(world) else {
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
            let viewport_size = [graph.viewport_width(), graph.viewport_height()];
            let sample_count = graph.sample_count();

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
                    let pass = context.pass();
                    let base_key = ImmediatePipelineKey {
                        color_format: target_settings.hdr_format,
                        depth_format: Some(target_settings.depth_format),
                        sample_count,
                        reactive,
                        pass_kind: GizmoPassKind::DepthVisible,
                    };
                    gpu_draw.draw(
                        pass,
                        resources.gpu,
                        base_key,
                        ImmediateStreamSlot::DepthVisible,
                        view_projection,
                        viewport_size,
                        &visible,
                    );
                    gpu_draw.draw(
                        pass,
                        resources.gpu,
                        ImmediatePipelineKey {
                            pass_kind: GizmoPassKind::DepthOccluded,
                            ..base_key
                        },
                        ImmediateStreamSlot::DepthOccluded,
                        view_projection,
                        viewport_size,
                        &occluded,
                    );
                });
            });
        });
    }
}

impl NativeRenderFeature for AcaciaImmediateDepthFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into()), PipelineSlot::Depth("depth".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }
}

/// Draws overlay primitives in both 2D and 3D views directly onto [`FRAME_TARGET_GRAPH_OUTPUT`].
pub struct AcaciaImmediateOverlayFeature;

impl AcaciaRenderFeature for AcaciaImmediateOverlayFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        IMMEDIATE_OVERLAY_FEATURE_ID
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterComposite)
    }

    fn order(&self) -> i32 {
        100
    }

    fn name(&self) -> &str {
        "Immediate Overlay"
    }

    fn description(&self) -> &str {
        "World-space SDF gizmo primitives and text labels drawn in 2D and 3D overlay passes"
    }

    fn add_passes(&self, graph: &mut RenderGraph, ctx: &RenderGraphContext<'_>) {
        crate::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let Some(view) = world.get_resource::<CurrentRenderView>() else {
                return;
            };
            let view_projection_mat = graph.output_view_projection(view.unjittered_view_projection);
            let view_projection = view_projection_mat.to_cols_array_2d();
            let batch = overlay_batch_for_camera(world, view.space);
            let labels = overlay_labels_for_camera(world, view.space);
            let viewport = graph.native_output_rect();
            let label_viewport = CameraViewportPixels {
                x: viewport.0,
                y: viewport.1,
                width: viewport.2,
                height: viewport.3,
            };
            let layer_2d = (view.space == RenderViewSpace::World3D)
                .then(|| graph.layer_2d_view())
                .flatten()
                .and_then(|layer| {
                    let batch_2d = batch_2d_for_mask(world, layer.culling_mask);
                    let labels_2d = labels_2d_for_mask(world, layer.culling_mask);
                    if batch_2d.is_none() && labels_2d.is_empty() {
                        return None;
                    }
                    let sub = crate::engine::viewport_pixel_rect(layer.viewport, viewport.2, viewport.3);
                    let rect = CameraViewportPixels {
                        x: viewport.0 + sub.x,
                        y: viewport.1 + sub.y,
                        width: sub.width,
                        height: sub.height,
                    };
                    Some((layer.view_projection, rect, batch_2d, labels_2d))
                });
            if batch.is_none() && labels.is_empty() && layer_2d.is_none() {
                return;
            }
            if !graph.has_resource(FRAME_TARGET_GRAPH_OUTPUT) {
                return;
            }

            graph.add_pass("immediate_overlay", |builder| {
                let target_id = builder.write_to(FRAME_TARGET_GRAPH_OUTPUT);
                builder.set_execute_with_world(move |context, world, resources| {
                    let Some(target_handle) = resources.allocations.texture_handle(target_id) else {
                        return;
                    };
                    let Ok(color_format) = resources.textures.format(target_handle) else {
                        return;
                    };
                    let pass = context.pass();
                    let overlay_key = ImmediatePipelineKey {
                        color_format,
                        depth_format: None,
                        sample_count: 1,
                        reactive: false,
                        pass_kind: GizmoPassKind::Overlay,
                    };
                    if let (Some(batch), Some(gpu_draw)) = (&batch, world.get_resource::<ImmediateDrawGpu>()) {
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
                            overlay_key,
                            ImmediateStreamSlot::Overlay,
                            view_projection,
                            [viewport.2, viewport.3],
                            batch,
                        );
                    }
                    for label in &labels {
                        draw_gizmo_label_in_view(pass, world, label, view_projection_mat, color_format, label_viewport);
                    }
                    if let Some((vp_2d, rect_2d, batch_2d, labels_2d)) = &layer_2d {
                        if let (Some(batch_2d), Some(gpu_draw)) = (batch_2d, world.get_resource::<ImmediateDrawGpu>()) {
                            pass.set_viewport(
                                rect_2d.x as f32,
                                rect_2d.y as f32,
                                rect_2d.width as f32,
                                rect_2d.height as f32,
                                0.0,
                                1.0,
                            );
                            pass.set_scissor_rect(rect_2d.x, rect_2d.y, rect_2d.width, rect_2d.height);
                            gpu_draw.draw(
                                pass,
                                resources.gpu,
                                overlay_key,
                                ImmediateStreamSlot::Overlay2D,
                                vp_2d.to_cols_array_2d(),
                                [rect_2d.width, rect_2d.height],
                                batch_2d,
                            );
                        }
                        for label in labels_2d {
                            draw_gizmo_label_in_view(pass, world, label, *vp_2d, color_format, *rect_2d);
                        }
                    }
                });
            });
        });
    }
}

impl NativeRenderFeature for AcaciaImmediateOverlayFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.into())]
    }
}

/// The view's projection without its jitter: immediate primitives hold
/// still on screen whatever the frame's jitter.
pub(super) fn world_view_projection(world: &World) -> Option<[[f32; 4]; 4]> {
    world
        .get_resource::<CurrentRenderView>()
        .map(|view| view.unjittered_view_projection.to_cols_array_2d())
}
