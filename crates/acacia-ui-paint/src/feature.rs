use acacia_ecs::GlobalTransform3D;
use acacia_ecs::World;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::RenderTargetSettings;
use acacia_render::{Camera3D, CurrentRenderCamera};
use glam::Mat4;

use crate::batch::{
    BatchKind, UiBatch, UiCanvasDrawEntry, UiDrawList, UiOverlayDrawList, UiScreenCameraDrawList,
    UiWorldSpaceDrawList,
};
use crate::gpu_buffers::UiGpuBuffers;
use crate::pipeline::UiPipelineRes;

/// Render all UI batches into the current render pass.
fn render_ui_batches(
    pass: &mut wgpu::RenderPass<'_>,
    batches: &[UiBatch],
    pipeline_res: &UiPipelineRes,
    gpu_buffers: &UiGpuBuffers,
    view_offset: u32,
    depth_test: bool,
) {
    for batch in batches {
        if batch.instance_count == 0 {
            continue;
        }
        if let Some([x, y, w, h]) = batch.scissor {
            pass.set_scissor_rect(x, y, w, h);
        }

        let first_vertex = batch.instance_start * 6;
        let vertex_count = batch.instance_count * 6;

        match batch.kind {
            BatchKind::Shadow => {
                let Some(ref bg) = gpu_buffers.shadow_bg else {
                    continue;
                };
                let pipeline = if depth_test {
                    &pipeline_res.shadow_depth_pipeline
                } else {
                    &pipeline_res.shadow_pipeline
                };
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, bg, &[view_offset]);
                pass.draw(first_vertex..first_vertex + vertex_count, 0..1);
            }
            BatchKind::Rect => {
                let Some(ref bg) = gpu_buffers.rect_bg else {
                    continue;
                };
                let pipeline = if depth_test {
                    &pipeline_res.rect_depth_pipeline
                } else {
                    &pipeline_res.rect_pipeline
                };
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, bg, &[view_offset]);
                pass.draw(first_vertex..first_vertex + vertex_count, 0..1);
            }
            BatchKind::Text => {
                let Some(ref bg0) = gpu_buffers.text_bg else {
                    continue;
                };
                let Some(ref bg1) = gpu_buffers.text_atlas_bg else {
                    continue;
                };
                let pipeline = if depth_test {
                    &pipeline_res.text_depth_pipeline
                } else {
                    &pipeline_res.text_pipeline
                };
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, bg0, &[view_offset]);
                pass.set_bind_group(1, bg1, &[]);
                pass.draw(first_vertex..first_vertex + vertex_count, 0..1);
            }
            BatchKind::Image => {
                let Some(ref bg0) = gpu_buffers.image_bg else {
                    continue;
                };
                let Some(ref bg1) = gpu_buffers.image_atlas_bg else {
                    continue;
                };
                let pipeline = if depth_test {
                    &pipeline_res.image_depth_pipeline
                } else {
                    &pipeline_res.image_pipeline
                };
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, bg0, &[view_offset]);
                pass.set_bind_group(1, bg1, &[]);
                pass.draw(first_vertex..first_vertex + vertex_count, 0..1);
            }
        }
    }
}

fn render_ui_entries(
    pass: &mut wgpu::RenderPass<'_>,
    entries: &[UiCanvasDrawEntry],
    draw_list: &UiDrawList,
    pipeline_res: &UiPipelineRes,
    gpu_buffers: &UiGpuBuffers,
    include_entry: impl Fn(&UiCanvasDrawEntry) -> bool,
    depth_test: impl Fn(&UiCanvasDrawEntry) -> bool,
) {
    let view_offset = gpu_buffers.view_dynamic_offset(0);
    for entry in entries {
        if entry.batch_count == 0 || !include_entry(entry) {
            continue;
        }
        let start = entry.batch_start.min(draw_list.batches.len());
        let end = start
            .saturating_add(entry.batch_count)
            .min(draw_list.batches.len());
        render_ui_batches(
            pass,
            &draw_list.batches[start..end],
            pipeline_res,
            gpu_buffers,
            view_offset,
            depth_test(entry),
        );
    }
}

fn world_canvas_matrix(
    entry: &UiCanvasDrawEntry,
    canvas_transform: &GlobalTransform3D,
    camera: &Camera3D,
    camera_transform: &GlobalTransform3D,
) -> [f32; 16] {
    let pixels_per_unit = entry.pixels_per_unit.max(0.0001);
    let world_width = entry.world_size[0].max(0.0001);
    let world_height = entry.world_size[1].max(0.0001);
    let local_from_pixels = Mat4::from_cols_array(&[
        1.0 / pixels_per_unit,
        0.0,
        0.0,
        0.0,
        0.0,
        -1.0 / pixels_per_unit,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        0.0,
        -world_width * 0.5,
        world_height * 0.5,
        0.0,
        1.0,
    ]);
    let rotation = if entry.face_camera {
        camera_transform.rotation
    } else {
        canvas_transform.rotation
    };
    let canvas_world = Mat4::from_scale_rotation_translation(
        canvas_transform.scale,
        rotation,
        canvas_transform.position,
    );
    let view_projection = camera.projection_matrix() * camera.view_matrix(camera_transform);
    (view_projection * canvas_world * local_from_pixels).to_cols_array()
}

pub struct UiOverlayFeature;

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
        let ldr_format = world
            .get_resource::<RenderTargetSettings>()
            .copied()
            .unwrap_or_default()
            .ldr_format;

        graph.add_pass("ui_overlay", |b| {
            b.read("ldr");
            b.write_color("ldr", ldr_format);
            b.set_execute_with_world(move |ctx, world, _res| {
                let Some(pipeline_res) = world.get_resource::<UiPipelineRes>() else {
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
                render_ui_entries(
                    ctx.wgpu_pass(),
                    &overlay_list.entries,
                    draw_list,
                    pipeline_res,
                    gpu_buffers,
                    |_| true,
                    |_| false,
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
        "UI Screen-Space Camera3D"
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
            .copied()
            .unwrap_or_default()
            .ldr_format;

        graph.add_pass("ui_screen_camera", |b| {
            b.read("ldr");
            b.read_depth("depth");
            b.write_color("ldr", ldr_format);
            b.set_execute_with_world(move |ctx, world, _res| {
                let Some(pipeline_res) = world.get_resource::<UiPipelineRes>() else {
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
                let Some(current_camera) =
                    world.get_resource::<acacia_render::CurrentRenderCamera>()
                else {
                    return;
                };
                if camera_list.entries.is_empty() {
                    return;
                }
                render_ui_entries(
                    ctx.wgpu_pass(),
                    &camera_list.entries,
                    draw_list,
                    pipeline_res,
                    gpu_buffers,
                    |entry| match entry.target_camera {
                        Some(target_camera) => Some(target_camera) == current_camera.entity,
                        None => current_camera.is_main,
                    },
                    |entry| entry.depth_test,
                );
            });
        });
    }
}

// ---------------------------------------------------------------------------
// WorldSpace: render UI to an offscreen texture bound to a world-space quad
// ---------------------------------------------------------------------------

pub struct UiWorldSpaceFeature;

impl RenderFeature for UiWorldSpaceFeature {
    fn id(&self) -> &'static str {
        "acacia::ui_world_space"
    }

    fn name(&self) -> &str {
        "UI World-Space"
    }

    fn description(&self) -> &str {
        "World-space UI rendered into the visible Acacia render pipeline"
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
            .copied()
            .unwrap_or_default()
            .ldr_format;

        graph.add_pass("ui_world_space", |b| {
            b.read("ldr");
            b.read_depth("depth");
            b.write_color("ldr", ldr_format);
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(pipeline_res) = world.get_resource::<UiPipelineRes>() else {
                    return;
                };
                let Some(draw_list) = world.get_resource::<UiDrawList>() else {
                    return;
                };
                let Some(world_list) = world.get_resource::<UiWorldSpaceDrawList>() else {
                    return;
                };
                let Some(gpu_buffers) = world.get_resource::<UiGpuBuffers>() else {
                    return;
                };
                if world_list.entries.is_empty() {
                    return;
                }
                let Some(current_camera) = world.get_resource::<CurrentRenderCamera>() else {
                    return;
                };
                let Some(camera_entity) = current_camera.entity else {
                    return;
                };
                let Some(camera) = world.get_component::<Camera3D>(camera_entity) else {
                    return;
                };
                let Some(camera_transform) =
                    world.get_component::<GlobalTransform3D>(camera_entity)
                else {
                    return;
                };

                let queue = res.gpu.queue();
                let pass = ctx.wgpu_pass();
                for (entry_index, entry) in world_list.entries.iter().enumerate() {
                    if entry.batch_count == 0 {
                        continue;
                    }
                    let Some(canvas_transform) =
                        world.get_component::<GlobalTransform3D>(entry.entity)
                    else {
                        continue;
                    };
                    let matrix =
                        world_canvas_matrix(entry, canvas_transform, camera, camera_transform);
                    let view_index = entry_index + 1;
                    gpu_buffers.upload_view_matrix_at(queue, view_index, &matrix);
                    let start = entry.batch_start.min(draw_list.batches.len());
                    let end = start
                        .saturating_add(entry.batch_count)
                        .min(draw_list.batches.len());
                    render_ui_batches(
                        pass,
                        &draw_list.batches[start..end],
                        pipeline_res,
                        gpu_buffers,
                        gpu_buffers.view_dynamic_offset(view_index),
                        entry.depth_test,
                    );
                }
            });
        });
    }
}
