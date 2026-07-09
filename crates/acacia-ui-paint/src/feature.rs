use std::collections::HashMap;

use acacia_ecs::World;
use acacia_ecs::{GlobalTransform2D, GlobalTransform3D, Resource};
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::{
    CurrentRenderCamera, CurrentRenderView, RenderTargetSettings, RenderViewSpace, ScreenSize,
};
use acacia_window::{CurrentRenderWindow, PRIMARY_WINDOW_ID};
use glam::{Mat4, Quat, Vec3, Vec4};

use crate::batch::{
    BatchKind, UiBatch, UiCanvasDrawEntry, UiDrawList, UiOverlayDrawList, UiScreenCameraDrawList,
    UiWorldSpaceDrawList,
};
use crate::gpu_buffers::UiGpuBuffers;
use crate::pipeline::UiPipelineRes;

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

/// Render all UI batches into the current render pass.
fn render_ui_batches(
    pass: &mut wgpu::RenderPass<'_>,
    batches: &[UiBatch],
    pipeline_res: &UiPipelineRes,
    gpu_buffers: &UiGpuBuffers,
    view_offset: u32,
    depth_test: bool,
    depth_attachment: bool,
    target_rect: Option<[i32; 4]>,
    render_target: Option<[u32; 4]>,
    layout_size: [f32; 2],
) {
    for batch in batches {
        if batch.instance_count == 0 {
            continue;
        }
        if let Some(target_rect) = target_rect {
            match batch.scissor {
                Some(scissor) => {
                    let Some([x, y, w, h]) = scale_scissor_to_target_rect(
                        scissor,
                        target_rect,
                        render_target,
                        layout_size,
                    ) else {
                        continue;
                    };
                    pass.set_scissor_rect(x, y, w, h);
                }
                None => {
                    let Some([x, y, w, h]) =
                        clamp_screen_rect_to_render_target(target_rect, render_target)
                    else {
                        continue;
                    };
                    pass.set_scissor_rect(x, y, w, h);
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
                } else if depth_attachment {
                    &pipeline_res.shadow_depth_always_pipeline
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
                } else if depth_attachment {
                    &pipeline_res.rect_depth_always_pipeline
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
                } else if depth_attachment {
                    &pipeline_res.text_depth_always_pipeline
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
                } else if depth_attachment {
                    &pipeline_res.image_depth_always_pipeline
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

fn scale_scissor_to_target_rect(
    [x, y, w, h]: [u32; 4],
    [target_x, target_y, target_width, target_height]: [i32; 4],
    render_target: Option<[u32; 4]>,
    layout_size: [f32; 2],
) -> Option<[u32; 4]> {
    if target_width <= 0 || target_height <= 0 {
        return None;
    }
    let layout_width = layout_size[0].max(1.0);
    let layout_height = layout_size[1].max(1.0);
    let scale_x = target_width as f32 / layout_width;
    let scale_y = target_height as f32 / layout_height;
    let sx = target_x as f32 + x as f32 * scale_x;
    let sy = target_y as f32 + y as f32 * scale_y;
    let sw = w as f32 * scale_x;
    let sh = h as f32 * scale_y;
    clamp_float_rect_to_render_target(sx, sy, sw, sh, render_target)
}

fn clamp_screen_rect_to_render_target(
    [x, y, w, h]: [i32; 4],
    render_target: Option<[u32; 4]>,
) -> Option<[u32; 4]> {
    clamp_float_rect_to_render_target(x as f32, y as f32, w as f32, h as f32, render_target)
}

fn clamp_float_rect_to_render_target(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    render_target: Option<[u32; 4]>,
) -> Option<[u32; 4]> {
    if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0
    {
        return None;
    }
    let [target_x, target_y, target_width, target_height] = render_target?;
    if target_width == 0 || target_height == 0 {
        return None;
    }
    let target_left = target_x as f32;
    let target_top = target_y as f32;
    let target_right = target_left + target_width as f32;
    let target_bottom = target_top + target_height as f32;
    let left = x.floor().max(target_left);
    let top = y.floor().max(target_top);
    let right = (x + w).ceil().min(target_right);
    let bottom = (y + h).ceil().min(target_bottom);
    if right <= left || bottom <= top {
        return None;
    }
    Some([
        left as u32,
        top as u32,
        (right - left) as u32,
        (bottom - top) as u32,
    ])
}

fn render_ui_entries(
    pass: &mut wgpu::RenderPass<'_>,
    entries: &[UiCanvasDrawEntry],
    draw_list: &UiDrawList,
    pipeline_res: &UiPipelineRes,
    gpu_buffers: &UiGpuBuffers,
    target_size: Option<(u32, u32)>,
    include_entry: impl Fn(&UiCanvasDrawEntry) -> bool,
    depth_attachment: bool,
    depth_test: impl Fn(&UiCanvasDrawEntry) -> bool,
    queue: &wgpu::Queue,
) {
    let render_target = target_size.map(|(width, height)| [0, 0, width, height]);
    for entry in entries {
        if entry.batch_count == 0 || !include_entry(entry) {
            continue;
        }
        let view_index = entry.view_index as usize;
        if let (Some(rect), Some((target_width, target_height))) = (entry.screen_rect, target_size)
        {
            if clamp_screen_rect_to_render_target(rect, render_target).is_none() {
                continue;
            }
            gpu_buffers.upload_screen_rect_view_matrix_at(
                queue,
                view_index,
                rect,
                target_width,
                target_height,
                entry.layout_size,
            );
        }
        let view_offset = gpu_buffers.view_dynamic_offset(view_index);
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
            depth_attachment,
            entry.screen_rect,
            render_target,
            entry.layout_size,
        );
        if entry.screen_rect.is_some() {
            if let Some((target_width, target_height)) = target_size {
                pass.set_scissor_rect(0, 0, target_width, target_height);
            }
        }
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
    current_camera: Option<&CurrentRenderCamera>,
    current_view: Option<&CurrentRenderView>,
    authoring_preview: bool,
) -> bool {
    let Some(target_camera) = entry.target_camera else {
        return false;
    };
    current_camera.is_some_and(|camera| Some(target_camera) == camera.entity)
        || current_view.is_some_and(|view| view.entity == Some(target_camera))
        || (authoring_preview
            && (entry.screen_rect.is_some() || current_camera.is_some_and(|camera| camera.is_main)))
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

fn world_canvas_matrix(
    entry: &UiCanvasDrawEntry,
    world: &World,
    view: &CurrentRenderView,
) -> Option<Mat4> {
    let placement = entry.world_placement?;
    let canvas_world = match view.space {
        RenderViewSpace::World3D => {
            let canvas_transform = world.get_component::<GlobalTransform3D>(placement)?;
            let rotation = if entry.face_camera {
                view.camera_rotation
            } else {
                canvas_transform.rotation
            };
            Mat4::from_scale_rotation_translation(
                canvas_transform.scale,
                rotation,
                canvas_transform.position,
            )
        }
        RenderViewSpace::World2D => {
            let canvas_transform = world.get_component::<GlobalTransform2D>(placement)?;
            let rotation = if entry.face_camera {
                Quat::IDENTITY
            } else {
                Quat::from_rotation_z(canvas_transform.rotation)
            };
            Mat4::from_scale_rotation_translation(
                Vec3::new(canvas_transform.scale.x, canvas_transform.scale.y, 1.0),
                rotation,
                Vec3::new(
                    canvas_transform.position.x,
                    canvas_transform.position.y,
                    0.0,
                ),
            )
        }
    };
    Some(view.view_projection * canvas_world * local_from_canvas_pixels(entry))
}

fn projected_canvas_is_stable(
    entry: &UiCanvasDrawEntry,
    matrix: Mat4,
    view: &CurrentRenderView,
) -> bool {
    if view.space != RenderViewSpace::World3D {
        return true;
    }
    let width = entry.layout_size[0].max(1.0);
    let height = entry.layout_size[1].max(1.0);
    let corners = [
        Vec4::new(0.0, 0.0, 0.0, 1.0),
        Vec4::new(width, 0.0, 0.0, 1.0),
        Vec4::new(width, height, 0.0, 1.0),
        Vec4::new(0.0, height, 0.0, 1.0),
    ];
    corners.iter().all(|corner| {
        let clip = matrix * *corner;
        clip.is_finite() && clip.w > 0.0001
    })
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
                false,
                |_| false,
                _res.gpu.queue(),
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
                if camera_list.entries.is_empty() {
                    return;
                }
                let current_camera = world.get_resource::<acacia_render::CurrentRenderCamera>();
                let render_window = current_render_window(world);
                let target_size = screen_target_size(world);
                let current_view = world.get_resource::<CurrentRenderView>();
                let authoring_preview = world
                    .get_resource::<UiScreenCameraAuthoringPreview>()
                    .is_some_and(UiScreenCameraAuthoringPreview::is_active);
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
                                current_view,
                                authoring_preview,
                            )
                    },
                    true,
                    |entry| entry.depth_test,
                    _res.gpu.queue(),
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
                let Some(current_view) = world.get_resource::<CurrentRenderView>() else {
                    return;
                };
                let screen = world
                    .get_resource::<ScreenSize>()
                    .copied()
                    .unwrap_or_default();
                let render_window = current_render_window(world);

                let queue = res.gpu.queue();
                let pass = ctx.wgpu_pass();
                for entry in &world_list.entries {
                    if entry.batch_count == 0 || !entry_targets_render_window(entry, render_window)
                    {
                        continue;
                    }
                    let Some(matrix) = world_canvas_matrix(entry, world, current_view) else {
                        continue;
                    };
                    if !projected_canvas_is_stable(entry, matrix, current_view) {
                        continue;
                    };
                    let view_index = entry.view_index as usize;
                    let matrix_cols = matrix.to_cols_array();
                    gpu_buffers.upload_view_matrix_at(queue, view_index, &matrix_cols);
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
                        true,
                        Some([
                            0,
                            0,
                            screen.width.max(1) as i32,
                            screen.height.max(1) as i32,
                        ]),
                        Some([0, 0, screen.width.max(1), screen.height.max(1)]),
                        entry.layout_size,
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
            world_placement: None,
            view_index: 0,
            layout_size: [320.0, 180.0],
            screen_rect: None,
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
            clamp_float_rect_to_render_target(0.0, 2.0, 392.0, 30.0, Some([0, 0, 320, 180])),
            Some([0, 2, 320, 30])
        );
        assert_eq!(
            clamp_float_rect_to_render_target(400.0, 0.0, 10.0, 10.0, Some([0, 0, 320, 180])),
            None
        );
        assert_eq!(
            clamp_float_rect_to_render_target(0.0, 200.0, 10.0, 10.0, Some([0, 0, 320, 180])),
            None
        );
    }

    #[test]
    fn scaled_scissor_rects_map_canvas_space_to_target_space() {
        assert_eq!(
            scale_scissor_to_target_rect(
                [480, 224, 96, 48],
                [0, 0, 600, 280],
                Some([0, 0, 600, 280]),
                [960.0, 448.0],
            ),
            Some([300, 140, 60, 30])
        );
    }

    #[test]
    fn scaled_scissor_rects_map_canvas_space_to_offset_target_rect() {
        assert_eq!(
            scale_scissor_to_target_rect(
                [16, 16, 32, 32],
                [32, 0, 64, 64],
                Some([0, 0, 128, 64]),
                [64.0, 64.0],
            ),
            Some([48, 16, 32, 32])
        );
    }
}
