use super::scissor::*;
use super::*;

/// Mapping from native output pixels (window or render-texture physical
/// pixels) into the attachment a UI pass writes.
///
/// Passes writing `FRAME_TARGET_GRAPH_OUTPUT` draw in native output pixels
/// directly. Passes writing an intermediate attachment such as `"ldr"` draw
/// into the virtual/scaled target whose `source_uv` region composite later
/// blits onto `native_output_rect`, so an entry's `screen_rect` is inverted
/// through that blit into target-pixel space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum ScreenRectSpace {
    NativeOutput,
    IntermediateTarget {
        native_output_rect: (u32, u32, u32, u32),
        source_uv: [f32; 4],
    },
}

impl ScreenRectSpace {
    pub(super) fn for_target(target: &str, graph: &RhiRenderGraph) -> Self {
        if target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
            Self::NativeOutput
        } else {
            Self::IntermediateTarget {
                native_output_rect: graph.native_output_rect(),
                source_uv: graph.output_upscale().source_uv,
            }
        }
    }

    pub(super) fn map_rect(self, [x, y, w, h]: [i32; 4], target_size: Option<(u32, u32)>) -> [f32; 4] {
        let native_rect = [x as f32, y as f32, w as f32, h as f32];
        let Self::IntermediateTarget {
            native_output_rect: (nx, ny, nw, nh),
            source_uv: [u0, v0, u1, v1],
        } = self
        else {
            return native_rect;
        };
        let Some((tw, th)) = target_size else {
            return native_rect;
        };
        if nw == 0 || nh == 0 || tw == 0 || th == 0 {
            return native_rect;
        }
        let tw = tw as f32;
        let th = th as f32;
        let nw = nw as f32;
        let nh = nh as f32;
        let u_span = (u1 - u0) * tw;
        let v_span = (v1 - v0) * th;
        [
            u0 * tw + ((x as f32 - nx as f32) / nw) * u_span,
            v0 * th + ((y as f32 - ny as f32) / nh) * v_span,
            (w as f32 / nw) * u_span,
            (h as f32 / nh) * v_span,
        ]
    }
}

pub(super) struct UIBatchRenderInput<'a> {
    /// The clips the batches name. A batch says which clip it was painted
    /// under; the rectangle it scissors to is read from here.
    pub(super) clips: &'a crate::clip::ClipTree,
    pub(super) pipeline_res: &'a UIPipelineRes,
    pub(super) gpu_buffers: &'a UIGpuBuffers,
    /// The first view matrix of the canvas these batches belong to. A batch
    /// samples the one its own view slot names, counted from here.
    pub(super) view_base: usize,
    pub(super) depth_test: bool,
    pub(super) depth_attachment: bool,
    /// Whether the pass carries a stencil the shaped clips can be cut out of.
    /// Only a pass that owns its depth attachment does; one sharing a camera's
    /// has no stencil to spend, and its shaped clips stay rectangular.
    pub(super) stencil: bool,
    pub(super) target_rect: Option<[f32; 4]>,
    pub(super) render_target: Option<[u32; 4]>,
    pub(super) layout_size: [f32; 2],
    /// Where the space these batches scissor in starts. A clip is stated in
    /// canvas pixels, and an isolated layer's surface starts at the layer's own
    /// origin rather than the canvas's, so its scissors are moved by that much.
    pub(super) clip_origin: [f32; 2],
    pub(super) clip_stop: crate::ClipId,
    pub(super) clip_scale: [f32; 2],
}

pub(super) struct UIEntryRenderInput<'a> {
    pub(super) draw_list: &'a UIDrawList,
    pub(super) pipeline_res: &'a UIPipelineRes,
    pub(super) gpu_buffers: &'a UIGpuBuffers,
    pub(super) target_size: Option<(u32, u32)>,
    pub(super) screen_rect_space: ScreenRectSpace,
    pub(super) depth_attachment: bool,
    /// Whether this pass, and the layer passes under it, carry a stencil.
    pub(super) stencil: bool,
    /// The isolated layers that were given a surface of their own. A layer
    /// listed here is composited where its batches sat; one that is not is
    /// drawn in place.
    pub(super) plans: &'a [UILayerPlan],
}

/// Render all UI batches into the current render pass.
pub(super) fn render_ui_batches(
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    batches: &[UIBatch],
    input: UIBatchRenderInput<'_>,
) {
    let UIBatchRenderInput {
        clips,
        pipeline_res,
        gpu_buffers,
        view_base,
        depth_test,
        depth_attachment,
        stencil,
        target_rect,
        render_target,
        layout_size,
        clip_origin,
        clip_stop,
        clip_scale,
    } = input;
    // The clips are stated in canvas pixels, so the masks that cut them are
    // drawn through the canvas's own view rather than any batch's transformed
    // one -- the same space the scissors below are computed in.
    let mask_view_offset = gpu_buffers.view_dynamic_offset(view_base);
    let mut cut = UIStencilCut::new(stencil, clip_stop);
    for batch in batches {
        if batch.instance_count == 0 {
            continue;
        }
        // Put back the marks of the clip that is being left while its own
        // scissor still stands, because that is the region they were made in.
        if !cut.holds(batch.clip) {
            cut.leave(pass, pipeline_res, gpu_buffers);
        }
        let scissor = clips.rect_since(batch.clip, clip_stop);
        if let Some(target_rect) = target_rect {
            match scissor {
                Some(scissor) => {
                    let Some([x, y, w, h]) =
                        scale_scissor_to_target_rect(scissor, target_rect, render_target, layout_size)
                    else {
                        continue;
                    };
                    pass.set_scissor_rect(x, y, w, h);
                }
                None => {
                    let Some([x, y, w, h]) = clamp_screen_rect_to_render_target(target_rect, render_target) else {
                        continue;
                    };
                    pass.set_scissor_rect(x, y, w, h);
                }
            }
        } else {
            match scissor {
                Some(scissor) => {
                    let Some([x, y, w, h]) =
                        clamp_scissor_to_render_target(scissor, clip_origin, clip_scale, render_target)
                    else {
                        continue;
                    };
                    pass.set_scissor_rect(x, y, w, h);
                }
                None => {
                    if let Some([x, y, w, h]) = full_render_target_scissor(render_target) {
                        pass.set_scissor_rect(x, y, w, h);
                    }
                }
            }
        }

        let vertices_per_instance = if batch.kind == BatchKind::Path { 1 } else { 6 };
        let first_vertex = batch.instance_start * vertices_per_instance;
        let vertex_count = batch.instance_count * vertices_per_instance;
        // A transformed batch samples a view matrix of its own, which is the
        // canvas's view with the batch's transform already folded in. That is
        // the whole of how a transform reaches the GPU: the instances are the
        // same untransformed quads either way.
        let view_offset = gpu_buffers.view_dynamic_offset(view_base + batch.view_slot as usize);
        cut.enter(pass, pipeline_res, gpu_buffers, clips, batch.clip, mask_view_offset);

        match batch.kind {
            BatchKind::Shadow => {
                let Some(ref bg) = gpu_buffers.frame().shadow.bind_group else {
                    continue;
                };
                pass.set_pipeline(batch_pipeline(
                    pipeline_res,
                    BatchKind::Shadow,
                    depth_test,
                    depth_attachment,
                    stencil,
                ));
                pass.set_bind_group(0, bg, &[view_offset]);
                pass.draw(first_vertex..first_vertex + vertex_count, 0..1);
            }
            BatchKind::Path => {
                let Some(group) = gpu_buffers.frame().path.bind_group() else {
                    continue;
                };
                pass.set_pipeline(batch_pipeline(
                    pipeline_res,
                    BatchKind::Path,
                    depth_test,
                    depth_attachment,
                    stencil,
                ));
                pass.set_bind_group(0, group, &[view_offset]);
                pass.draw(first_vertex..first_vertex + vertex_count, 0..1);
            }
            BatchKind::Rect => {
                let Some(ref bg) = gpu_buffers.frame().rect.bind_group else {
                    continue;
                };
                pass.set_pipeline(batch_pipeline(
                    pipeline_res,
                    BatchKind::Rect,
                    depth_test,
                    depth_attachment,
                    stencil,
                ));
                pass.set_bind_group(0, bg, &[view_offset]);
                pass.draw(first_vertex..first_vertex + vertex_count, 0..1);
            }
            BatchKind::Text => {
                let Some(ref bg0) = gpu_buffers.frame().text.bind_group else {
                    continue;
                };
                let Some(bg1) = gpu_buffers.text_atlas_bind_group(batch.image_sampler) else {
                    continue;
                };
                pass.set_pipeline(batch_pipeline(
                    pipeline_res,
                    BatchKind::Text,
                    depth_test,
                    depth_attachment,
                    stencil,
                ));
                pass.set_bind_group(0, bg0, &[view_offset]);
                pass.set_bind_group(1, bg1, &[]);
                pass.draw(first_vertex..first_vertex + vertex_count, 0..1);
            }
            BatchKind::Image => {
                let Some(ref bg0) = gpu_buffers.frame().image.bind_group else {
                    continue;
                };
                let Some(image_source) = batch.image_source.as_ref() else {
                    continue;
                };
                let Some(bg1) = gpu_buffers.image_bind_group(image_source, batch.image_sampler) else {
                    continue;
                };
                // Use a YUV sampling pipeline for planar or NV12 video frames.
                pass.set_pipeline(match gpu_buffers.yuv_source_kind(image_source) {
                    Some(kind) => pipeline_res.yuv(kind).select(depth_test, depth_attachment, stencil),
                    None => batch_pipeline(pipeline_res, BatchKind::Image, depth_test, depth_attachment, stencil),
                });
                pass.set_bind_group(0, bg0, &[view_offset]);
                pass.set_bind_group(1, bg1, &[]);
                pass.draw(first_vertex..first_vertex + vertex_count, 0..1);
            }
            BatchKind::Gradient => {
                let frame = gpu_buffers.frame();
                let (Some(bg0), Some(bg1)) = (&frame.gradient.bind_group, &frame.gradient_stops_bg) else {
                    continue;
                };
                pass.set_pipeline(batch_pipeline(
                    pipeline_res,
                    BatchKind::Gradient,
                    depth_test,
                    depth_attachment,
                    stencil,
                ));
                pass.set_bind_group(0, bg0, &[view_offset]);
                pass.set_bind_group(1, bg1, &[]);
                pass.draw(first_vertex..first_vertex + vertex_count, 0..1);
            }
        }
    }
    // Nothing else drawn into this pass -- another canvas, or the composite of
    // a layer -- expects to find marks left behind.
    cut.leave(pass, pipeline_res, gpu_buffers);
}

pub(super) fn render_ui_entries(
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    entries: &[UICanvasDrawEntry],
    input: UIEntryRenderInput<'_>,
    include_entry: impl Fn(&UICanvasDrawEntry) -> bool,
    depth_test: impl Fn(&UICanvasDrawEntry) -> bool,
    mut composite: impl FnMut(&mut acacia_gpu::api::RenderPass<'_>, UILayerId, &[f32; 16], bool, usize, [u32; 4]),
) {
    let UIEntryRenderInput {
        draw_list,
        pipeline_res,
        gpu_buffers,
        target_size,
        screen_rect_space,
        depth_attachment,
        stencil,
        plans,
    } = input;
    let render_target = target_size.map(|(width, height)| [0, 0, width, height]);
    for entry in entries {
        if !include_entry(entry) {
            continue;
        }
        let view_index = entry.view_index as usize;
        let target_rect = entry
            .screen_rect
            .map(|rect| screen_rect_space.map_rect(rect, target_size));
        if let (Some(rect), Some((target_width, target_height))) = (target_rect, target_size) {
            if clamp_screen_rect_to_render_target(rect, render_target).is_none() {
                continue;
            }
            gpu_buffers.record_screen_rect_view_matrix_at(
                pass,
                view_index,
                rect,
                target_width,
                target_height,
                entry.layout_size,
            );
        }
        let start = entry.batch_start.min(draw_list.batches.len());
        let end = start.saturating_add(entry.batch_count).min(draw_list.batches.len());
        let base = entry_base_view_matrix(entry, target_size, screen_rect_space);
        record_transform_views(pass, gpu_buffers, &draw_list.batches[start..end], view_index, &base);
        for step in ui_canvas_steps(&draw_list.layers, plans, start..end, entry.id()) {
            match step {
                UILayerStep::Batches(range) => render_ui_batches(
                    pass,
                    &draw_list.batches[range],
                    UIBatchRenderInput {
                        clips: &draw_list.clips,
                        pipeline_res,
                        gpu_buffers,
                        view_base: view_index,
                        depth_test: depth_test(entry),
                        depth_attachment,
                        stencil,
                        target_rect,
                        render_target,
                        layout_size: entry.layout_size,
                        clip_origin: [0.0, 0.0],
                        clip_stop: crate::ClipId::ROOT,
                        // The base view maps the logical canvas onto the full
                        // target when no explicit screen rectangle is present.
                        // Scissors must follow the same mapping as the geometry.
                        clip_scale: target_size.map_or([1.0; 2], |(width, height)| {
                            [
                                width as f32 / entry.layout_size[0].max(1.0),
                                height as f32 / entry.layout_size[1].max(1.0),
                            ]
                        }),
                    },
                ),
                UILayerStep::Composite(layer) => {
                    // Restore the canvas extent before applying the layer boundary clip.
                    let canvas = match target_rect {
                        Some(rect) => clamp_screen_rect_to_render_target(rect, render_target),
                        None => full_render_target_scissor(render_target),
                    };
                    if let Some([x, y, w, h]) = canvas {
                        pass.set_scissor_rect(x, y, w, h);
                    }
                    if let Some(canvas) = canvas {
                        composite(pass, layer, &base, depth_test(entry), view_index, canvas);
                    }
                }
            }
        }
        if let Some((target_width, target_height)) = target_size {
            pass.set_scissor_rect(0, 0, target_width, target_height);
        }
    }
}

/// The view matrix `entry`'s own batches are drawn under, before any batch
/// transform is folded into it.
///
/// This is the matrix the upload pass already put in the entry's view slot,
/// worked out again rather than read back, because a transformed batch has to
/// be composed on top of exactly the same one.
pub(super) fn entry_base_view_matrix(
    entry: &UICanvasDrawEntry,
    target_size: Option<(u32, u32)>,
    screen_rect_space: ScreenRectSpace,
) -> [f32; 16] {
    match (entry.screen_rect, target_size) {
        (Some(rect), Some((width, height))) => screen_rect_orthographic_2d(
            screen_rect_space.map_rect(rect, Some((width, height))),
            width,
            height,
            entry.layout_size,
        ),
        _ => orthographic_2d(entry.layout_size[0].max(1.0), entry.layout_size[1].max(1.0)),
    }
}

/// One canvas's view matrix with a batch's transform folded in ahead of it, so
/// the batch's untransformed instances land where the transform says.
fn view_matrix_through(base: &[f32; 16], transform: [f32; 16]) -> [f32; 16] {
    (Mat4::from_cols_array(base) * Mat4::from_cols_array(&transform)).to_cols_array()
}

/// Write the view matrix of every transform `batches` asks to be drawn
/// through, into the slots that follow `view_base`.
///
/// Each slot is written once. Batches appear in the order their slots were
/// numbered, so a slot above every slot seen so far is one nothing has written
/// yet -- and writing the same slot twice in one pass is what that avoids.
pub(super) fn record_transform_views(
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    gpu_buffers: &UIGpuBuffers,
    batches: &[UIBatch],
    view_base: usize,
    base: &[f32; 16],
) {
    let mut recorded = 0u32;
    for batch in batches {
        let Some(transform) = batch.transform else {
            continue;
        };
        if batch.view_slot <= recorded {
            continue;
        }
        recorded = batch.view_slot;
        gpu_buffers.record_view_matrix_at(
            pass,
            view_base + batch.view_slot as usize,
            &view_matrix_through(base, transform),
        );
    }
}

pub(super) fn full_render_target_scissor(render_target: Option<[u32; 4]>) -> Option<[u32; 4]> {
    render_target.and_then(|[x, y, width, height]| (width > 0 && height > 0).then_some([x, y, width, height]))
}

/// The pixels the pass will actually draw into. Window metrics may still name
/// the previous frame while a resized attachment is already in use.
pub(super) fn render_target_size(
    res: &acacia_render::context::RenderResources<'_>,
    target_id: acacia_render::VirtualResourceId,
) -> Option<(u32, u32)> {
    let handle = res.allocations.attachment_handle(target_id)?;
    let texture = res.textures.texture(handle).ok()?;
    Some((texture.width(), texture.height()))
}

pub(super) fn current_render_window(world: &World) -> acacia_window::WindowId {
    world
        .get_resource::<CurrentRenderWindow>()
        .map(|window| window.0)
        .unwrap_or(PRIMARY_WINDOW_ID)
}

pub(super) fn entry_targets_render_window(entry: &UICanvasDrawEntry, render_window: acacia_window::WindowId) -> bool {
    entry.target_window == render_window
}

pub(super) fn screen_camera_entry_targets_current_camera(
    entry: &UICanvasDrawEntry,
    current_camera: Option<&CurrentRenderCamera>,
    current_view: Option<&CurrentRenderView>,
    authoring_preview: bool,
) -> bool {
    let Some(target_camera) = entry.target_camera else {
        return false;
    };
    current_camera.is_some_and(|camera| Some(target_camera) == camera.entity)
        || current_view.is_some_and(|view| view.entity == Some(target_camera))
        || (authoring_preview && (entry.screen_rect.is_some() || current_camera.is_some_and(|camera| camera.is_main)))
}

fn local_from_canvas_pixels(entry: &UICanvasDrawEntry) -> Mat4 {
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

pub(crate) fn world_canvas_matrix(entry: &UICanvasDrawEntry, world: &World, view: &CurrentRenderView) -> Option<Mat4> {
    let canvas_world =
        crate::renderer::ui_canvas_world_transform(world, entry.world_placement?, entry.face_camera, view)?;
    Some(view.view_projection * canvas_world * local_from_canvas_pixels(entry))
}

pub(super) fn projected_canvas_is_stable(entry: &UICanvasDrawEntry, matrix: Mat4, view: &CurrentRenderView) -> bool {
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
