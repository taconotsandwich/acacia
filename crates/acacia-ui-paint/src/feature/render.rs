use super::*;

pub(super) struct UiBatchRenderInput<'a> {
    /// The clips the batches name. A batch says which clip it was painted
    /// under; the rectangle it scissors to is read from here.
    pub(super) clips: &'a crate::clip::ClipTree,
    pub(super) pipeline_res: &'a UiPipelineRes,
    pub(super) gpu_buffers: &'a UiGpuBuffers,
    /// The first view matrix of the canvas these batches belong to. A batch
    /// samples the one its own view slot names, counted from here.
    pub(super) view_base: usize,
    pub(super) depth_test: bool,
    pub(super) depth_attachment: bool,
    /// Whether the pass carries a stencil the shaped clips can be cut out of.
    /// Only a pass that owns its depth attachment does; one sharing a camera's
    /// has no stencil to spend, and its shaped clips stay rectangular.
    pub(super) stencil: bool,
    pub(super) target_rect: Option<[i32; 4]>,
    pub(super) render_target: Option<[u32; 4]>,
    pub(super) layout_size: [f32; 2],
    /// Where the space these batches scissor in starts. A clip is stated in
    /// canvas pixels, and an isolated layer's surface starts at the layer's own
    /// origin rather than the canvas's, so its scissors are moved by that much.
    pub(super) clip_origin: [f32; 2],
}

pub(super) struct UiEntryRenderInput<'a> {
    pub(super) draw_list: &'a UiDrawList,
    pub(super) pipeline_res: &'a UiPipelineRes,
    pub(super) gpu_buffers: &'a UiGpuBuffers,
    pub(super) target_size: Option<(u32, u32)>,
    pub(super) depth_attachment: bool,
    /// Whether this pass, and the layer passes under it, carry a stencil.
    pub(super) stencil: bool,
    /// The isolated layers that were given a surface of their own. A layer
    /// listed here is composited where its batches sat; one that is not is
    /// drawn in place.
    pub(super) plans: &'a [UiLayerPlan],
}

/// Render all UI batches into the current render pass.
pub(super) fn render_ui_batches(
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    batches: &[UiBatch],
    input: UiBatchRenderInput<'_>,
) {
    let UiBatchRenderInput {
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
    } = input;
    // The clips are stated in canvas pixels, so the masks that cut them are
    // drawn through the canvas's own view rather than any batch's transformed
    // one -- the same space the scissors below are computed in.
    let mask_view_offset = gpu_buffers.view_dynamic_offset(view_base);
    let mut cut = UiStencilCut::new(stencil);
    for batch in batches {
        if batch.instance_count == 0 {
            continue;
        }
        // Put back the marks of the clip that is being left while its own
        // scissor still stands, because that is the region they were made in.
        if !cut.holds(batch.clip) {
            cut.leave(pass, pipeline_res, gpu_buffers);
        }
        let scissor = clips.scissor(batch.clip);
        if let Some(target_rect) = target_rect {
            match scissor {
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
        } else {
            match scissor {
                Some(scissor) => {
                    let Some([x, y, w, h]) =
                        clamp_scissor_to_render_target(scissor, clip_origin, render_target)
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

        let first_vertex = batch.instance_start * 6;
        let vertex_count = batch.instance_count * 6;
        // A transformed batch samples a view matrix of its own, which is the
        // canvas's view with the batch's transform already folded in. That is
        // the whole of how a transform reaches the GPU: the instances are the
        // same untransformed quads either way.
        let view_offset = gpu_buffers.view_dynamic_offset(view_base + batch.view_slot as usize);
        cut.enter(
            pass,
            pipeline_res,
            gpu_buffers,
            clips,
            batch.clip,
            mask_view_offset,
        );

        match batch.kind {
            BatchKind::Shadow => {
                let Some(ref bg) = gpu_buffers.shadow_bg else {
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
            BatchKind::Rect => {
                let Some(ref bg) = gpu_buffers.rect_bg else {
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
                let Some(ref bg0) = gpu_buffers.text_bg else {
                    continue;
                };
                let Some(ref bg1) = gpu_buffers.text_atlas_bg else {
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
                let Some(ref bg0) = gpu_buffers.image_bg else {
                    continue;
                };
                let Some(image_source) = batch.image_source.as_ref() else {
                    continue;
                };
                let Some(bg1) = gpu_buffers.image_bind_group(image_source, batch.image_sampler)
                else {
                    continue;
                };
                pass.set_pipeline(batch_pipeline(
                    pipeline_res,
                    BatchKind::Image,
                    depth_test,
                    depth_attachment,
                    stencil,
                ));
                pass.set_bind_group(0, bg0, &[view_offset]);
                pass.set_bind_group(1, bg1, &[]);
                pass.draw(first_vertex..first_vertex + vertex_count, 0..1);
            }
            BatchKind::Gradient => {
                let Some(ref bg0) = gpu_buffers.gradient_bg else {
                    continue;
                };
                // A gradient batch names no source: every gradient in a frame
                // reads the one ramp texture, so the binding is the same for
                // all of them and is looked up rather than carried. It is
                // sampled smooth because a ramp is a colour line to interpolate
                // along, not pixels an element asked to keep sharp.
                let Some(bg1) = gpu_buffers
                    .image_bind_group(&UiImageSource::GradientRamps, UiImageSampler::Smooth)
                else {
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

pub(super) fn scale_scissor_to_target_rect(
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

/// The rectangle a clip scissors to, in the pixels of the pass drawing it.
///
/// An isolated layer draws its own batches into a surface that begins at the
/// layer's bounds, and the clips those batches name are still stated in canvas
/// pixels, so the scissor is the clip moved back by that origin. `origin` is
/// zero for anything drawn straight onto a canvas, which is the case the fast
/// path below is for.
pub(super) fn clamp_scissor_to_render_target(
    [x, y, w, h]: [u32; 4],
    origin: [f32; 2],
    render_target: Option<[u32; 4]>,
) -> Option<[u32; 4]> {
    if render_target.is_none() && origin == [0.0, 0.0] {
        return (w > 0 && h > 0).then_some([x, y, w, h]);
    }

    clamp_float_rect_to_render_target(
        x as f32 - origin[0],
        y as f32 - origin[1],
        w as f32,
        h as f32,
        render_target,
    )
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
    let Some([target_x, target_y, target_width, target_height]) = render_target else {
        let left = x.floor().max(0.0);
        let top = y.floor().max(0.0);
        let right = (x + w).ceil().max(0.0);
        let bottom = (y + h).ceil().max(0.0);
        if right <= left || bottom <= top {
            return None;
        }
        return Some([
            left as u32,
            top as u32,
            (right - left) as u32,
            (bottom - top) as u32,
        ]);
    };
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

pub(super) fn render_ui_entries(
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    entries: &[UiCanvasDrawEntry],
    input: UiEntryRenderInput<'_>,
    include_entry: impl Fn(&UiCanvasDrawEntry) -> bool,
    depth_test: impl Fn(&UiCanvasDrawEntry) -> bool,
    mut composite: impl FnMut(&mut acacia_gpu::api::RenderPass<'_>, UiLayerId, &[f32; 16], bool),
) {
    let UiEntryRenderInput {
        draw_list,
        pipeline_res,
        gpu_buffers,
        target_size,
        depth_attachment,
        stencil,
        plans,
    } = input;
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
        let end = start
            .saturating_add(entry.batch_count)
            .min(draw_list.batches.len());
        let base = entry_base_view_matrix(entry, target_size);
        record_transform_views(
            pass,
            gpu_buffers,
            &draw_list.batches[start..end],
            view_index,
            &base,
        );
        for step in ui_canvas_steps(&draw_list.layers, plans, start..end) {
            match step {
                UiLayerStep::Batches(range) => render_ui_batches(
                    pass,
                    &draw_list.batches[range],
                    UiBatchRenderInput {
                        clips: &draw_list.clips,
                        pipeline_res,
                        gpu_buffers,
                        view_base: view_index,
                        depth_test: depth_test(entry),
                        depth_attachment,
                        stencil,
                        target_rect: entry.screen_rect,
                        render_target,
                        layout_size: entry.layout_size,
                        clip_origin: [0.0, 0.0],
                    },
                ),
                UiLayerStep::Composite(layer) => {
                    // A composite covers the whole canvas: what it puts back
                    // was already clipped on the way into its surface.
                    let canvas = match entry.screen_rect {
                        Some(rect) => clamp_screen_rect_to_render_target(rect, render_target),
                        None => full_render_target_scissor(render_target),
                    };
                    if let Some([x, y, w, h]) = canvas {
                        pass.set_scissor_rect(x, y, w, h);
                    }
                    composite(pass, layer, &base, depth_test(entry));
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
fn entry_base_view_matrix(entry: &UiCanvasDrawEntry, target_size: Option<(u32, u32)>) -> [f32; 16] {
    match (entry.screen_rect, target_size) {
        (Some(rect), Some((width, height))) => {
            screen_rect_orthographic_2d(rect, width, height, entry.layout_size)
        }
        _ => orthographic_2d(entry.layout_size[0].max(1.0), entry.layout_size[1].max(1.0)),
    }
}

/// One canvas's view matrix with a batch's transform folded in ahead of it, so
/// the batch's untransformed instances land where the transform says.
fn view_matrix_through(base: &[f32; 16], transform: [f32; 6]) -> [f32; 16] {
    let [a, b, c, d, tx, ty] = transform;
    let local = Mat4::from_cols_array(&[
        a, b, 0.0, 0.0, //
        c, d, 0.0, 0.0, //
        0.0, 0.0, 1.0, 0.0, //
        tx, ty, 0.0, 1.0,
    ]);
    (Mat4::from_cols_array(base) * local).to_cols_array()
}

/// Write the view matrix of every transform `batches` asks to be drawn
/// through, into the slots that follow `view_base`.
///
/// Each slot is written once. Batches appear in the order their slots were
/// numbered, so a slot above every slot seen so far is one nothing has written
/// yet -- and writing the same slot twice in one pass is what that avoids.
pub(super) fn record_transform_views(
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    gpu_buffers: &UiGpuBuffers,
    batches: &[UiBatch],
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
    render_target.and_then(|[x, y, width, height]| {
        (width > 0 && height > 0).then_some([x, y, width, height])
    })
}

pub(super) fn screen_target_size(world: &World) -> Option<(u32, u32)> {
    world
        .get_resource::<ScreenSize>()
        .map(|screen| (screen.width.max(1), screen.height.max(1)))
}

pub(super) fn current_render_window(world: &World) -> acacia_window::WindowId {
    world
        .get_resource::<CurrentRenderWindow>()
        .map(|window| window.0)
        .unwrap_or(PRIMARY_WINDOW_ID)
}

pub(super) fn entry_targets_render_window(
    entry: &UiCanvasDrawEntry,
    render_window: acacia_window::WindowId,
) -> bool {
    entry.target_window == render_window
}

pub(super) fn screen_camera_entry_targets_current_camera(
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

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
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

pub(super) fn world_canvas_matrix(
    entry: &UiCanvasDrawEntry,
    world: &World,
    view: &CurrentRenderView,
) -> Option<Mat4> {
    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    {
        let _ = (entry, world, view);
        None
    }
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    {
        let placement = entry.world_placement?;
        let canvas_world: Mat4 = match view.space {
            #[cfg(feature = "dimension-3d")]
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
            #[cfg(not(feature = "dimension-3d"))]
            RenderViewSpace::World3D => return None,
            #[cfg(feature = "dimension-2d")]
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
            #[cfg(not(feature = "dimension-2d"))]
            RenderViewSpace::World2D => return None,
        };
        Some(view.view_projection * canvas_world * local_from_canvas_pixels(entry))
    }
}

pub(super) fn projected_canvas_is_stable(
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
