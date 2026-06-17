use acacia_core::ComponentTypeId;
use acacia_ecs::World;
use acacia_ecs::{GlobalTransform2D, GlobalTransform3D, Resource};
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::RenderTargetSettings;
use acacia_render::{Camera3D, CurrentRenderCamera};
use acacia_sprite::{build_view_projection, Camera2D, PixelsPerUnit, ScreenSize};
use acacia_window::{CurrentRenderWindow, PRIMARY_WINDOW_ID};
use glam::{Mat4, Quat, Vec3};

use crate::batch::{
    BatchKind, UiBatch, UiCanvasDrawEntry, UiDrawList, UiOverlayDrawList, UiScreenCameraDrawList,
    UiWorldSpaceDrawList,
};
use crate::gpu_buffers::UiGpuBuffers;
use crate::pipeline::UiPipelineRes;

/// Editor authoring mode for ScreenSpaceCamera UI.
///
/// When present, the main render camera may preview all screen-space camera UI
/// entries for the current window, including entries that target an authored
/// camera entity different from the editor camera. Runtime render paths do not
/// insert this resource, so Game View and player builds keep exact
/// target-camera filtering.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UiScreenCameraAuthoringPreview;

impl Resource for UiScreenCameraAuthoringPreview {}

/// Render all UI batches into the current render pass.
fn render_ui_batches(
    pass: &mut wgpu::RenderPass<'_>,
    batches: &[UiBatch],
    pipeline_res: &UiPipelineRes,
    gpu_buffers: &UiGpuBuffers,
    view_offset: u32,
    depth_test: bool,
    target_size: Option<(u32, u32)>,
) {
    for batch in batches {
        if batch.instance_count == 0 {
            continue;
        }
        if let Some((target_width, target_height)) = target_size {
            match batch.scissor {
                Some(scissor) => {
                    let Some([x, y, w, h]) =
                        clamp_scissor_to_target(scissor, target_width, target_height)
                    else {
                        continue;
                    };
                    pass.set_scissor_rect(x, y, w, h);
                }
                None => {
                    pass.set_scissor_rect(0, 0, target_width, target_height);
                }
            }
        } else if let Some([x, y, w, h]) = batch.scissor {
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
                let Some(image_key) = batch.image_key.as_deref() else {
                    continue;
                };
                let Some(bg1) = gpu_buffers.image_bind_group(image_key) else {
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

fn clamp_scissor_to_target(
    [x, y, w, h]: [u32; 4],
    target_width: u32,
    target_height: u32,
) -> Option<[u32; 4]> {
    if target_width == 0 || target_height == 0 || x >= target_width || y >= target_height {
        return None;
    }
    let w = w.min(target_width - x);
    let h = h.min(target_height - y);
    (w > 0 && h > 0).then_some([x, y, w, h])
}

fn render_ui_entries(
    pass: &mut wgpu::RenderPass<'_>,
    entries: &[UiCanvasDrawEntry],
    draw_list: &UiDrawList,
    pipeline_res: &UiPipelineRes,
    gpu_buffers: &UiGpuBuffers,
    target_size: Option<(u32, u32)>,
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
            target_size,
        );
    }
}

fn screen_target_size(world: &World) -> Option<(u32, u32)> {
    world
        .get_resource::<ScreenSize>()
        .map(|screen| (screen.width.max(1), screen.height.max(1)))
}

fn current_render_window(world: &World) -> acacia_window::WindowId {
    world
        .get_resource::<CurrentRenderWindow>()
        .map(|window| window.0)
        .unwrap_or(PRIMARY_WINDOW_ID)
}

fn entry_targets_render_window(
    entry: &UiCanvasDrawEntry,
    render_window: acacia_window::WindowId,
) -> bool {
    entry.target_window == render_window
}

fn screen_camera_entry_targets_current_camera(
    entry: &UiCanvasDrawEntry,
    current_camera: &CurrentRenderCamera,
    authoring_preview: bool,
) -> bool {
    match entry.target_camera {
        Some(target_camera) => {
            Some(target_camera) == current_camera.entity
                || (authoring_preview && current_camera.is_main)
        }
        None => current_camera.is_main,
    }
}

fn local_from_canvas_pixels(entry: &UiCanvasDrawEntry) -> Mat4 {
    let pixels_per_unit = entry.pixels_per_unit.max(0.0001);
    let world_width = entry.world_size[0].max(0.0001);
    let world_height = entry.world_size[1].max(0.0001);
    Mat4::from_cols_array(&[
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
    ])
}

fn world_canvas_3d_matrix(
    entry: &UiCanvasDrawEntry,
    canvas_transform: &GlobalTransform3D,
    camera: &Camera3D,
    camera_transform: &GlobalTransform3D,
) -> [f32; 16] {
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
    (view_projection * canvas_world * local_from_canvas_pixels(entry)).to_cols_array()
}

fn active_camera2d(world: &World) -> Option<(Camera2D, GlobalTransform2D)> {
    let camera_tid = ComponentTypeId::of::<Camera2D>();
    let transform_tid = ComponentTypeId::of::<GlobalTransform2D>();
    let mut active: Option<(Camera2D, GlobalTransform2D)> = None;

    for table in world.archetypes().tables_iter() {
        if !(table.has_component(camera_tid) && table.has_component(transform_tid)) {
            continue;
        }
        for &entity in table.entities() {
            let Some(camera) = world.get_component::<Camera2D>(entity).copied() else {
                continue;
            };
            let Some(transform) = world.get_component::<GlobalTransform2D>(entity).copied() else {
                continue;
            };
            if active
                .as_ref()
                .map(|(current, _)| camera.priority > current.priority)
                .unwrap_or(true)
            {
                active = Some((camera, transform));
            }
        }
    }

    active
}

fn world_canvas_2d_matrix(
    entry: &UiCanvasDrawEntry,
    canvas_transform: &GlobalTransform2D,
    camera: &Camera2D,
    camera_transform: &GlobalTransform2D,
    screen: &ScreenSize,
    ppu: &PixelsPerUnit,
) -> [f32; 16] {
    let canvas_world = Mat4::from_scale_rotation_translation(
        Vec3::new(canvas_transform.scale.x, canvas_transform.scale.y, 1.0),
        Quat::from_rotation_z(canvas_transform.rotation),
        Vec3::new(
            canvas_transform.position.x,
            canvas_transform.position.y,
            0.0,
        ),
    );
    let view_projection = build_view_projection(camera, camera_transform.position, screen, ppu);
    (view_projection * canvas_world * local_from_canvas_pixels(entry)).to_cols_array()
}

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

fn build_ui_overlay_pass(target: &'static str, graph: &mut RenderGraph, world: &World) {
    let format = if target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
        world
            .get_resource::<acacia_render::FrameTarget>()
            .map(|target| target.format)
            .unwrap_or_else(|| {
                world
                    .get_resource::<RenderTargetSettings>()
                    .copied()
                    .unwrap_or_default()
                    .ldr_format
            })
    } else {
        world
            .get_resource::<RenderTargetSettings>()
            .copied()
            .unwrap_or_default()
            .ldr_format
    };

    graph.add_pass("ui_overlay", |b| {
        b.read(target);
        b.write_color(target, format);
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
            let render_window = current_render_window(world);
            let target_size = screen_target_size(world);
            render_ui_entries(
                ctx.wgpu_pass(),
                &overlay_list.entries,
                draw_list,
                pipeline_res,
                gpu_buffers,
                target_size,
                |entry| entry_targets_render_window(entry, render_window),
                |_| false,
            );
        });
    });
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
                let render_window = current_render_window(world);
                let target_size = screen_target_size(world);
                let authoring_preview = world
                    .get_resource::<UiScreenCameraAuthoringPreview>()
                    .is_some();
                render_ui_entries(
                    ctx.wgpu_pass(),
                    &camera_list.entries,
                    draw_list,
                    pipeline_res,
                    gpu_buffers,
                    target_size,
                    |entry| {
                        entry_targets_render_window(entry, render_window)
                            && screen_camera_entry_targets_current_camera(
                                entry,
                                current_camera,
                                authoring_preview,
                            )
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
                let camera3d_context = world
                    .get_resource::<CurrentRenderCamera>()
                    .and_then(|current| current.entity)
                    .and_then(|camera_entity| {
                        let camera = world.get_component::<Camera3D>(camera_entity)?;
                        let transform = world.get_component::<GlobalTransform3D>(camera_entity)?;
                        Some((camera, transform))
                    });
                let camera2d_context = active_camera2d(world);
                if camera3d_context.is_none() && camera2d_context.is_none() {
                    return;
                }
                let screen = world
                    .get_resource::<ScreenSize>()
                    .copied()
                    .unwrap_or_default();
                let ppu = world
                    .get_resource::<PixelsPerUnit>()
                    .copied()
                    .unwrap_or_default();
                let render_window = current_render_window(world);

                let queue = res.gpu.queue();
                let pass = ctx.wgpu_pass();
                for (entry_index, entry) in world_list.entries.iter().enumerate() {
                    if entry.batch_count == 0 || !entry_targets_render_window(entry, render_window)
                    {
                        continue;
                    }
                    let matrix = if let Some((camera, camera_transform)) = camera3d_context {
                        world.get_component::<GlobalTransform3D>(entry.entity).map(
                            |canvas_transform| {
                                world_canvas_3d_matrix(
                                    entry,
                                    canvas_transform,
                                    camera,
                                    camera_transform,
                                )
                            },
                        )
                    } else {
                        None
                    }
                    .or_else(|| {
                        let (camera, camera_transform) = camera2d_context?;
                        let canvas_transform =
                            world.get_component::<GlobalTransform2D>(entry.entity)?;
                        Some(world_canvas_2d_matrix(
                            entry,
                            canvas_transform,
                            &camera,
                            &camera_transform,
                            &screen,
                            &ppu,
                        ))
                    });
                    let Some(matrix) = matrix else {
                        continue;
                    };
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
                        Some((screen.width.max(1), screen.height.max(1))),
                    );
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(target_window: acacia_window::WindowId) -> UiCanvasDrawEntry {
        UiCanvasDrawEntry {
            entity: acacia_core::Entity::new(0, 1),
            target_window,
            sort_order: 0,
            target_camera: None,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: false,
            face_camera: false,
            batch_start: 0,
            batch_count: 1,
        }
    }

    #[test]
    fn entries_match_only_the_current_render_window() {
        let primary = entry(PRIMARY_WINDOW_ID);
        let secondary = entry(acacia_window::WindowId(7));

        assert!(entry_targets_render_window(&primary, PRIMARY_WINDOW_ID));
        assert!(!entry_targets_render_window(&secondary, PRIMARY_WINDOW_ID));
        assert!(entry_targets_render_window(
            &secondary,
            acacia_window::WindowId(7)
        ));
    }

    #[test]
    fn missing_current_render_window_defaults_to_primary() {
        let world = World::new();
        assert_eq!(current_render_window(&world), PRIMARY_WINDOW_ID);
    }

    #[test]
    fn scissor_rects_are_clamped_to_the_render_target() {
        assert_eq!(
            clamp_scissor_to_target([0, 2, 392, 30], 320, 180),
            Some([0, 2, 320, 30])
        );
        assert_eq!(clamp_scissor_to_target([400, 0, 10, 10], 320, 180), None);
        assert_eq!(clamp_scissor_to_target([0, 200, 10, 10], 320, 180), None);
    }
}
