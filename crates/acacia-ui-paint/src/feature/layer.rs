use std::collections::HashMap;

use acacia_render::VirtualResourceId;
use acacia_render::builder::PassBuilder;

use super::*;

/// Graph resource handles (`result_id`, optional `backdrop_id`) declared for a
/// set of isolated UI layers at pass-build time.
#[derive(Clone, Default)]
pub struct UILayerHandles(HashMap<UILayerId, (VirtualResourceId, Option<VirtualResourceId>)>);

impl UILayerHandles {
    pub(super) fn from_map(map: HashMap<UILayerId, (VirtualResourceId, Option<VirtualResourceId>)>) -> Self {
        Self(map)
    }

    pub(super) fn get(&self, layer: UILayerId) -> Option<(VirtualResourceId, Option<VirtualResourceId>)> {
        self.0.get(&layer).copied()
    }

    pub(super) fn into_iter(self) -> impl Iterator<Item = (UILayerId, (VirtualResourceId, Option<VirtualResourceId>))> {
        self.0.into_iter()
    }
}

/// The name the render graph knows one layer's surface by: what the layer drew,
/// before anything was done to it.
pub(super) fn ui_layer_surface_name(target: &str, layer: UILayerId) -> String {
    format!("ui_layer_{target}_{}", layer.value())
}

fn ui_layer_result_name(target: &str, plan: &UILayerPlan) -> String {
    ui_layer_filter_name(target, plan, plan.passes.len())
}

/// The copy of what lies behind a layer, drawn for a blend that reads it.
fn ui_layer_backdrop_name(target: &str, plan: &UILayerPlan) -> Option<String> {
    plan.composite
        .blend
        .reads_backdrop()
        .then(|| format!("{}_backdrop", ui_layer_surface_name(target, plan.layer)))
}

/// Declare reads for every surface `plans` produce and return their handles.
pub(super) fn declare_layer_reads<'a>(
    builder: &mut PassBuilder<'_>,
    target: &str,
    plans: impl IntoIterator<Item = &'a UILayerPlan>,
) -> UILayerHandles {
    let mut handles = HashMap::new();
    for plan in plans {
        let result = builder.read(&ui_layer_result_name(target, plan));
        let backdrop = ui_layer_backdrop_name(target, plan).map(|name| builder.read(&name));
        handles.insert(plan.layer, (result, backdrop));
    }
    UILayerHandles(handles)
}

fn ui_layer_filter_name(target: &str, plan: &UILayerPlan, stage: usize) -> String {
    let surface = ui_layer_surface_name(target, plan.layer);
    if stage == 0 {
        surface
    } else {
        format!("{surface}_filter_{stage}")
    }
}

/// One pass drawing into a surface of the layer planned at `index`: what the
/// layer holds, or, `behind`, what lies behind it.
#[derive(Clone, Copy)]
struct SurfaceDraw {
    index: usize,
    behind: bool,
}

#[derive(Clone)]
struct LayerTargets {
    prefix: &'static str,
    root: String,
    format: acacia_rhi::TextureFormat,
    screen_rect_space: ScreenRectSpace,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn add_ui_layer_passes(
    target: &'static str,
    root_target: &str,
    format: acacia_rhi::TextureFormat,
    screen_rect_space: ScreenRectSpace,
    graph: &mut RhiRenderGraph,
    plans: &Arc<Vec<UILayerPlan>>,
    layers: &crate::UILayerTree,
    entry: &UICanvasDrawEntry,
) {
    let targets = LayerTargets {
        prefix: target,
        root: root_target.to_owned(),
        format,
        screen_rect_space,
    };
    for (index, plan) in plans.iter().enumerate() {
        if plan.parent == UILayerId::ROOT && plan.canvas == entry.id() {
            add_layer(&targets, graph, plans, layers, entry, index);
        }
    }
}

fn add_layer(
    targets: &LayerTargets,
    graph: &mut RhiRenderGraph,
    plans: &Arc<Vec<UILayerPlan>>,
    layers: &crate::UILayerTree,
    entry: &UICanvasDrawEntry,
    index: usize,
) {
    let plan = &plans[index];
    for (child_index, child) in plans.iter().enumerate() {
        if child.parent == plan.layer {
            add_layer(targets, graph, plans, layers, entry, child_index);
        }
    }
    // A blend that reads its backdrop composites against a copy of what lies
    // behind the layer, drawn the way a backdrop filter's surface is.
    if let Some(backdrop) = ui_layer_backdrop_name(targets.prefix, plan) {
        let draw = SurfaceDraw { index, behind: true };
        add_surface_pass(targets.clone(), graph, plans, layers, entry, draw, backdrop);
    }
    let surface = ui_layer_surface_name(targets.prefix, plan.layer);
    let draw = SurfaceDraw {
        index,
        behind: plan.backdrop,
    };
    add_surface_pass(targets.clone(), graph, plans, layers, entry, draw, surface);
    add_ui_filter_passes(targets, graph, plans, index);
}

/// The pass that draws `draw` into the surface the graph knows as `surface`.
fn add_surface_pass(
    targets: LayerTargets,
    graph: &mut RhiRenderGraph,
    plans: &Arc<Vec<UILayerPlan>>,
    layers: &crate::UILayerTree,
    entry: &UICanvasDrawEntry,
    draw: SurfaceDraw,
    surface: String,
) {
    let plan = &plans[draw.index];
    let steps = super::backdrop::source_steps(layers, plans, plan, entry, draw.behind);
    let (width, height) = plan.surface;
    let child_indices: Vec<usize> = steps
        .iter()
        .filter_map(|step| {
            let UILayerStep::Composite(child) = step else {
                return None;
            };
            let (child_index, _) = ui_layer_plan(plans, *child)?;
            Some(child_index)
        })
        .collect();
    let capture = draw.behind && plan.parent == UILayerId::ROOT;
    let pass_plans = Arc::clone(plans);
    let pass_entry = entry.clone();
    let pass_name = surface.clone();
    let format = targets.format;
    let screen_rect_space = targets.screen_rect_space;
    let prefix = targets.prefix;
    let root = targets.root;
    graph.add_pass(&pass_name, |b| {
        let layer_handles = declare_layer_reads(b, prefix, child_indices.iter().map(|&idx| &plans[idx]));
        let root_id = capture.then(|| b.read(&root));
        b.write_color_fixed(&surface, format, width, height);
        b.write_depth_region(
            &format!("{surface}_stencil"),
            crate::pipeline::UI_STENCIL_FORMAT,
            acacia_rhi::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        b.set_stencil(acacia_render::pass::StencilPassConfig {
            load: acacia_rhi::LoadOp::Clear(0),
            store: acacia_rhi::StoreOp::Discard,
        });
        b.set_execute_with_world(move |ctx, world, res| {
            draw_ui_layer(
                ctx,
                world,
                res,
                format,
                screen_rect_space,
                &pass_plans,
                &pass_entry,
                draw,
                root_id,
                &layer_handles,
            );
        });
    });
}

fn add_ui_filter_passes(
    targets: &LayerTargets,
    graph: &mut RhiRenderGraph,
    plans: &Arc<Vec<UILayerPlan>>,
    index: usize,
) {
    let plan = &plans[index];
    for stage in 0..plan.passes.len() {
        let from = ui_layer_filter_name(targets.prefix, plan, stage);
        let to = ui_layer_filter_name(targets.prefix, plan, stage + 1);
        let (width, height) = plan.surface;
        let pass_plans = Arc::clone(plans);
        let format = targets.format;
        let pass_name = to.clone();
        let under = match plan.passes[stage] {
            UIEffectPass::Shadow { source, .. } if source != stage => {
                Some(ui_layer_filter_name(targets.prefix, plan, source))
            }
            _ => None,
        };
        graph.add_pass(&pass_name, |b| {
            let from_id = b.read(&from);
            let under_id = under.as_deref().map(|name| b.read(name));
            b.write_color_fixed_with_clear(&to, format, width, height, acacia_rhi::Color::TRANSPARENT);
            b.set_execute_with_world(move |ctx, world, res| {
                draw_ui_layer_filter(ctx, world, res, format, &pass_plans, index, stage, from_id, under_id);
            });
        });
    }
}

/// Draw what one isolated layer holds, or what lies behind it, into a surface
/// the size of the layer's.
#[allow(clippy::too_many_arguments)]
fn draw_ui_layer(
    ctx: &mut acacia_render::context::RenderPassContext<'_>,
    world: &World,
    res: &acacia_render::context::RenderResources<'_>,
    format: acacia_rhi::TextureFormat,
    screen_rect_space: ScreenRectSpace,
    plans: &[UILayerPlan],
    entry: &UICanvasDrawEntry,
    draw: SurfaceDraw,
    root_id: Option<VirtualResourceId>,
    layer_handles: &UILayerHandles,
) {
    let Some(plan) = plans.get(draw.index) else {
        return;
    };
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

    let base = plan.view_matrix();
    let [x, y, width, height] = plan.surface_rect();
    let steps = super::backdrop::source_steps(&draw_list.layers, plans, plan, entry, draw.behind);
    let parent_clip = ui_layer_plan(plans, plan.parent).map_or(crate::ClipId::ROOT, |(_, parent)| parent.boundary_clip);
    let clip_stop = if draw.behind { parent_clip } else { plan.boundary_clip };
    let batches = if draw.behind {
        entry.batch_start..draw_list.layers.batches(plan.layer).start
    } else {
        draw_list.layers.batches(plan.layer)
    };
    let pass = ctx.pass();

    // The attachment arrives cleared to the graph's clear colour, or holding
    // whatever the pool last left in it. Neither is the transparent black a
    // layer has to accumulate onto, so the layer writes that itself.
    pass.set_scissor_rect(x, y, width, height);
    pass.set_pipeline(&pipeline_res.stencil.layer_clear);
    pass.draw(0..6, 0..1);
    if let Some(root_id) = root_id {
        super::backdrop::capture_root(
            pass,
            res,
            pipeline_res,
            &gpu_buffers,
            root_id,
            entry,
            plan,
            screen_rect_space,
        );
    }

    gpu_buffers.record_view_matrix_at(pass, plan.view_base, &base);
    record_transform_views(pass, &gpu_buffers, &draw_list.batches[batches], plan.view_base, &base);

    for step in steps {
        match step {
            UILayerStep::Batches(range) => render_ui_batches(
                pass,
                &draw_list.batches[range],
                UIBatchRenderInput {
                    clips: &draw_list.clips,
                    pipeline_res,
                    gpu_buffers: &gpu_buffers,
                    view_base: plan.view_base,
                    depth_test: false,
                    depth_attachment: false,
                    stencil: true,
                    target_rect: None,
                    render_target: Some(plan.surface_rect()),
                    layout_size: [width as f32, height as f32],
                    clip_origin: [plan.bounds[0], plan.bounds[1]],
                    clip_stop,
                    clip_scale: plan.raster_scale,
                },
            ),
            UILayerStep::Composite(child) => {
                pass.set_scissor_rect(x, y, width, height);
                composite_ui_layer(
                    pass,
                    res,
                    child,
                    UILayerCompositeInput {
                        pipeline_res,
                        gpu_buffers: &gpu_buffers,
                        clips: &draw_list.clips,
                        layer_handles,
                        plans,
                        base: &base,
                        attachment: CompositeTarget::Stencil {
                            stop: clip_stop,
                            view_base: plan.view_base,
                            size: plan.surface,
                            viewport: plan.surface_rect(),
                        },
                    },
                );
            }
        }
    }
}

/// Run one pass of a layer's effect chain over the previous stage's surface.
#[allow(clippy::too_many_arguments)]
fn draw_ui_layer_filter(
    ctx: &mut acacia_render::context::RenderPassContext<'_>,
    world: &World,
    res: &acacia_render::context::RenderResources<'_>,
    format: acacia_rhi::TextureFormat,
    plans: &[UILayerPlan],
    index: usize,
    stage: usize,
    from_id: VirtualResourceId,
    under_id: Option<VirtualResourceId>,
) {
    use acacia_render::filters::{
        BlurAxis, FilterGpu, SeparableBlurSpec, ShadowSpec, record_separable_blur, record_shadow,
    };

    let Some(plan) = plans.get(index) else {
        return;
    };
    let Some(view) = graph_texture_view(res, from_id) else {
        return;
    };
    let result = match &plan.passes[stage] {
        UIEffectPass::Shader(spec) => {
            let Some(material_cache) = world.get_resource::<crate::UIMaterialGpuCache>() else {
                return;
            };
            let Some(draw_list) = world.get_resource::<UIDrawList>() else {
                return;
            };
            crate::material::draw_ui_material_pass(
                ctx,
                res.gpu,
                &material_cache,
                &draw_list,
                plans,
                plan,
                stage,
                format,
                view,
                spec,
            )
            .map_err(|error| error.to_string())
        }
        UIEffectPass::Blur { axis, sigma } => {
            let (Some(filters), Some(gpu_buffers)) =
                (world.get_resource::<FilterGpu>(), world.get_resource::<UIGpuBuffers>())
            else {
                return;
            };
            let slot = gpu_buffers.filter_uniforms.slot(plan.uniform_base + stage + 1);
            let blur_axis = match axis {
                crate::UIBlurAxis::Across => BlurAxis::Horizontal,
                crate::UIBlurAxis::Down => BlurAxis::Vertical,
            };
            let scale = plan.raster_scale[match axis {
                crate::UIBlurAxis::Across => 0,
                crate::UIBlurAxis::Down => 1,
            }];
            let spec = SeparableBlurSpec::ui_layer(blur_axis, plan.content, plan.surface, *sigma * scale);
            record_separable_blur(ctx, res.gpu, &filters, &slot, format, 1, view, None, &spec)
                .map_err(|error| error.to_string())
        }
        UIEffectPass::Color(effect) => {
            let (Some(pipelines), Some(gpu_buffers)) = (
                world.get_resource::<UIPipelines>(),
                world.get_resource::<UIGpuBuffers>(),
            ) else {
                return;
            };
            let Some(pipeline_res) = pipelines.for_format(format) else {
                return;
            };
            let slot = plan.uniform_base + stage + 1;
            let ortho = crate::gpu_buffers::orthographic_2d(plan.surface.0.max(1) as f32, plan.surface.1.max(1) as f32);
            let dest = [0.0, 0.0, plan.content.0 as f32, plan.content.1 as f32];
            let mut uniform = UICompositeUniform::new(ortho, dest, plan.content, plan.surface, effect);
            let extent = [
                plan.content.0 as f32 / plan.raster_scale[0],
                plan.content.1 as f32 / plan.raster_scale[1],
            ];
            let mask = mask_view(&gpu_buffers, effect, &mut uniform, plan, extent);
            let Some(bind_group) = gpu_buffers.composite_bind_group(res.gpu, pipeline_res, slot, view, mask) else {
                return;
            };
            let pass = ctx.pass();
            gpu_buffers.record_composite_at(pass, slot, &uniform);
            let flavours = pipeline_res.composite.for_blend(acacia_ui_api::UIBlendMode::Normal);
            pass.set_pipeline(&flavours.plain);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..6, 0..1);
            return;
        }
        // The shadow's coverage is the stage just written; what lands on top is
        // the stage before the blur.
        UIEffectPass::Shadow { offset, color, .. } => {
            let (Some(filters), Some(gpu_buffers)) =
                (world.get_resource::<FilterGpu>(), world.get_resource::<UIGpuBuffers>())
            else {
                return;
            };
            let slot = gpu_buffers.filter_uniforms.slot(plan.uniform_base + stage + 1);
            let Some(above) = graph_texture_view(res, under_id.unwrap_or(from_id)) else {
                return;
            };
            let offset = [offset[0] * plan.raster_scale[0], offset[1] * plan.raster_scale[1]];
            let color = if format.is_srgb() {
                *color
            } else {
                crate::color::linear_to_srgb(*color)
            };
            let spec = ShadowSpec::ui_layer(plan.content, plan.surface, offset, color);
            record_shadow(ctx, res.gpu, &filters, &slot, format, 1, above, view, None, &spec)
                .map_err(|error| error.to_string())
        }
    };
    if let Err(error) = result {
        tracing::warn!("ui layer filter pass failed: {error}");
    }
}

/// Put one layer's surface back into whatever composites it, with the effect it
/// was isolated for applied on the way.
///
/// `base` is that parent's own view matrix, so the same call serves a layer
/// landing on a canvas and a layer landing in another layer's surface.
#[derive(Clone, Copy)]
pub(super) enum CompositeTarget {
    Stencil {
        stop: crate::ClipId,
        view_base: usize,
        size: (u32, u32),
        viewport: [u32; 4],
    },
    Depth {
        test: bool,
        attached: bool,
    },
}

pub(super) struct UILayerCompositeInput<'a> {
    pub pipeline_res: &'a UIPipelineRes,
    pub gpu_buffers: &'a UIGpuBuffers,
    pub clips: &'a crate::ClipTree,
    pub layer_handles: &'a UILayerHandles,
    pub plans: &'a [UILayerPlan],
    pub base: &'a [f32; 16],
    pub attachment: CompositeTarget,
}

pub(super) fn composite_ui_layer(
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    res: &acacia_render::context::RenderResources<'_>,
    child: UILayerId,
    input: UILayerCompositeInput<'_>,
) {
    let UILayerCompositeInput {
        pipeline_res,
        gpu_buffers,
        clips,
        layer_handles,
        plans,
        base,
        attachment,
    } = input;
    let Some((_, plan)) = ui_layer_plan(plans, child) else {
        return;
    };
    let Some((result_id, backdrop_id)) = layer_handles.get(child) else {
        return;
    };
    let Some(view) = graph_texture_view(res, result_id) else {
        return;
    };
    let backdrop = match backdrop_id {
        Some(id) => {
            let Some(backdrop) = graph_texture_view(res, id) else {
                return;
            };
            Some(backdrop)
        }
        None => None,
    };
    let mut cut = match attachment {
        CompositeTarget::Stencil {
            stop,
            view_base,
            size,
            viewport,
        } => {
            let scissor = match clips.rect_since(plan.boundary_clip, stop) {
                Some(rect) => projected_clip_scissor(rect, base, size, viewport),
                None => Some(viewport),
            };
            let Some([x, y, width, height]) = scissor else {
                return;
            };
            pass.set_scissor_rect(x, y, width, height);
            let mut cut = UIStencilCut::new(true, stop);
            cut.enter(
                pass,
                pipeline_res,
                gpu_buffers,
                clips,
                plan.boundary_clip,
                gpu_buffers.view_dynamic_offset(view_base),
            );
            Some(cut)
        }
        CompositeTarget::Depth { .. } => None,
    };
    let slot = plan.uniform_base;
    let mut uniform = UICompositeUniform::new(*base, plan.bounds, plan.content, plan.surface, &plan.composite);
    let extent = [plan.bounds[2], plan.bounds[3]];
    let mask = mask_view(gpu_buffers, &plan.composite, &mut uniform, plan, extent);
    gpu_buffers.record_composite_at(pass, slot, &uniform);
    // The backdrop is bound where a mask would be: a layer whose blend reads
    // one runs its mask as a pass of its own.
    let Some(bind_group) = gpu_buffers.composite_bind_group(res.gpu, pipeline_res, slot, view, backdrop.or(mask))
    else {
        return;
    };
    let flavours = pipeline_res.composite.for_blend(plan.composite.blend);
    pass.set_pipeline(match attachment {
        CompositeTarget::Stencil { .. } => &flavours.stencil,
        CompositeTarget::Depth { attached: false, .. } => &flavours.plain,
        CompositeTarget::Depth {
            test: true,
            attached: true,
        } => &flavours.depth,
        CompositeTarget::Depth {
            test: false,
            attached: true,
        } => &flavours.depth_always,
    });
    pass.set_bind_group(0, &bind_group, &[]);
    pass.draw(0..6, 0..1);
    if let Some(cut) = &mut cut {
        cut.leave(pass, pipeline_res, gpu_buffers);
    }
}

/// The mask `effect` reads, with `uniform` told where it lies.
///
/// The pass being recorded covers `extent` canvas units from the corner of
/// the layer's bounds, and the mask is read over the layer's mask bounds.
/// A mask whose pixels have not arrived leaves the layer as it is, rather than
/// hiding what it covers until they do.
fn mask_uv_bounds(plan: &UILayerPlan, extent: [f32; 2]) -> [f32; 4] {
    let mut mask_uv = [0.0; 4];
    for (axis, extent) in extent.into_iter().enumerate() {
        let mask_extent = plan.mask_bounds[axis + 2].max(f32::MIN_POSITIVE);
        mask_uv[axis] = (plan.bounds[axis] - plan.mask_bounds[axis]) / mask_extent;
        mask_uv[axis + 2] = mask_uv[axis] + extent / mask_extent;
    }
    mask_uv
}

fn mask_view<'a>(
    gpu_buffers: &'a UIGpuBuffers,
    effect: &UILayerComposite,
    uniform: &mut UICompositeUniform,
    plan: &UILayerPlan,
    extent: [f32; 2],
) -> Option<&'a acacia_gpu::api::TextureView> {
    uniform.mask_uv = mask_uv_bounds(plan, extent);
    uniform.mask_dest = [plan.bounds[0], plan.bounds[1], extent[0], extent[1]];
    let Some((source, _)) = effect.mask.as_ref() else {
        uniform.params[1] = 0.0;
        return None;
    };
    let (view, natural_size) = match source {
        crate::layer::UIMaskSource::Image(image) => {
            let view = gpu_buffers.image_source_view(image);
            if view.is_none() {
                uniform.params[1] = 0.0;
                return None;
            }
            let size = gpu_buffers.image_source_size(image).map(|[w, h]| [w as f32, h as f32]);
            (view, size)
        }
        crate::layer::UIMaskSource::Gradient(grad_mask) => {
            if let Some((stop_start, stop_count)) = gpu_buffers.mask_stop_range(&grad_mask.gradient)
                && stop_count > 0
            {
                let line = grad_mask.gradient.geometry().line(grad_mask.size);
                uniform.mask_gradient_line = [line.origin[0], line.origin[1], line.extent[0], line.extent[1]];
                uniform.mask_gradient_size = grad_mask.size;
                uniform.mask_gradient_kind = grad_mask.gradient.geometry().shader_kind();
                uniform.mask_gradient_repeating = u32::from(grad_mask.gradient.is_repeating());
                uniform.mask_gradient_stops = [
                    stop_start,
                    stop_count,
                    grad_mask.gradient.color_space().shader_code(),
                    0,
                ];
                (None, Some(grad_mask.size))
            } else {
                uniform.params[1] = 0.0;
                return None;
            }
        }
    };
    if let Some(placement) = &plan.mask_placement {
        let origin_size = [placement.local_origin[2], placement.local_origin[3]];
        let natural = natural_size.unwrap_or(origin_size);
        let (tile_origin, tile_size, tile_spacing, repeat_mode) =
            crate::upload::resolved_background_tiles(placement.layout, natural, origin_size);
        uniform.mask_inverse = placement.canvas_to_local;
        uniform.mask_origin = placement.local_origin;
        uniform.mask_clip = placement.local_clip.unwrap_or([0.0; 4]);
        uniform.mask_tile_origin = tile_origin;
        uniform.mask_tile_size = tile_size;
        uniform.mask_tile_spacing = tile_spacing;
        uniform.mask_repeat_mode = repeat_mode;
        uniform.mask_flags = [1, u32::from(placement.local_clip.is_some()), 0, 0];
    }
    view
}

fn projected_clip_scissor(
    [x, y, width, height]: [f32; 4],
    base: &[f32; 16],
    size: (u32, u32),
    viewport: [u32; 4],
) -> Option<[u32; 4]> {
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let matrix = Mat4::from_cols_array(base);
    let corners = [[x, y], [x + width, y], [x, y + height], [x + width, y + height]];
    let mut min = [f32::INFINITY; 2];
    let mut max = [f32::NEG_INFINITY; 2];
    for [x, y] in corners {
        let p = matrix * Vec4::new(x, y, 0.0, 1.0);
        if !p.is_finite() || p.w <= 0.0 {
            return None;
        }
        let pixel = [
            (p.x / p.w + 1.0) * 0.5 * size.0 as f32,
            (1.0 - p.y / p.w) * 0.5 * size.1 as f32,
        ];
        for axis in 0..2 {
            min[axis] = min[axis].min(pixel[axis]);
            max[axis] = max[axis].max(pixel[axis]);
        }
    }
    super::scissor::clamp_float_rect_to_render_target(min[0], min[1], max[0] - min[0], max[1] - min[1], Some(viewport))
}

/// The texture the render graph is holding for `resource`, if it has one.
pub(super) fn graph_texture_view<'a>(
    res: &'a acacia_render::context::RenderResources<'_>,
    resource: VirtualResourceId,
) -> Option<&'a acacia_gpu::api::TextureView> {
    let handle = res.allocations.texture_handle(resource)?;
    res.textures.view(handle).ok()
}

#[cfg(test)]
#[path = "../tests/feature/layer/mod.rs"]
mod tests;
