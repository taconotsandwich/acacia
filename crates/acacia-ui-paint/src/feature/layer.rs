use super::*;

/// The name the render graph knows one layer's surface by: what the layer drew,
/// before anything was done to it.
pub(super) fn ui_layer_surface_name(target: &str, layer: UiLayerId) -> String {
    format!("ui_layer_{target}_{}", layer.index())
}

/// The name of the surface a layer is composited from.
///
/// A blurred layer is composited from what the second half of its blur wrote
/// rather than from what it drew, so the two names come apart for exactly the
/// layers a blur was asked of, and everything that reads a layer's result --
/// its parent's declared reads, and the composite itself -- asks for it by
/// this name without knowing which case it is in.
pub(super) fn ui_layer_result_name(target: &str, plan: &UiLayerPlan) -> String {
    let surface = ui_layer_surface_name(target, plan.layer);
    if plan.effect.is_blurred() {
        format!("{surface}_blurred")
    } else {
        surface
    }
}

/// Give every isolated layer of the frame a pass of its own.
///
/// The passes are added deepest first, which is the order they have to run in:
/// a layer composites its children, so their surfaces have to exist before it
/// draws. The graph works that order out for itself from the surfaces each pass
/// reads -- this only makes sure the reads are declared.
///
/// A surface is written by exactly one pass and read by exactly one pass, and
/// both come from the same plan, so a surface the frame writes is always a
/// surface the frame goes on to use.
pub(super) fn add_ui_layer_passes(
    target: &'static str,
    format: acacia_gpu::api::TextureFormat,
    graph: &mut RenderGraph,
    plans: &Arc<Vec<UiLayerPlan>>,
    entries: &[UiCanvasDrawEntry],
) {
    for index in (0..plans.len()).rev() {
        let plan = &plans[index];
        if !entries.iter().any(|entry| entry.entity == plan.canvas) {
            continue;
        }
        let surface = ui_layer_surface_name(target, plan.layer);
        let (width, height) = plan.surface;
        let children: Vec<String> = plans
            .iter()
            .filter(|child| child.parent == plan.layer)
            .map(|child| ui_layer_result_name(target, child))
            .collect();
        let pass_plans = Arc::clone(plans);
        let pass_name = surface.clone();
        graph.add_pass(&pass_name, |b| {
            for child in children {
                b.read(&child);
            }
            b.write_color_fixed(&surface, format, width, height);
            b.write_depth_region(
                &format!("{surface}_stencil"),
                crate::pipeline::UI_STENCIL_FORMAT,
                acacia_gpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
            b.set_stencil(acacia_render::pass::StencilPassConfig {
                load: acacia_gpu::LoadOp::Clear(0),
                store: acacia_gpu::StoreOp::Discard,
            });
            b.set_execute_with_world(move |ctx, world, res| {
                draw_ui_layer(ctx, world, res, target, &pass_plans, index);
            });
        });
        add_ui_blur_passes(target, format, graph, plans, index);
    }
}

/// The two passes a blurred layer's surface goes through on its way to being
/// composited, and none at all for a layer that asked for no blur.
///
/// A Gaussian is separable, so the pair costs what one pass of the same reach
/// would in each direction rather than the square of it, and the pair is what
/// the composite then reads.
fn add_ui_blur_passes(
    target: &'static str,
    format: acacia_gpu::api::TextureFormat,
    graph: &mut RenderGraph,
    plans: &Arc<Vec<UiLayerPlan>>,
    index: usize,
) {
    let plan = &plans[index];
    if !plan.effect.is_blurred() {
        return;
    }
    let surface = ui_layer_surface_name(target, plan.layer);
    let across = format!("{surface}_blur");
    let down = ui_layer_result_name(target, plan);
    let axis = UiBlurAxis::Across;
    add_ui_blur_pass(format, graph, plans, index, axis, surface, across.clone());
    add_ui_blur_pass(format, graph, plans, index, UiBlurAxis::Down, across, down);
}

/// One half of a layer's blur: a pass reading `from` and writing `to`, both the
/// size of the layer's own surface.
fn add_ui_blur_pass(
    format: acacia_gpu::api::TextureFormat,
    graph: &mut RenderGraph,
    plans: &Arc<Vec<UiLayerPlan>>,
    index: usize,
    axis: UiBlurAxis,
    from: String,
    to: String,
) {
    let (width, height) = plans[index].surface;
    let pass_plans = Arc::clone(plans);
    let source = from.clone();
    let pass_name = to.clone();
    graph.add_pass(&pass_name, |b| {
        b.read(&from);
        b.write_color_fixed(&to, format, width, height);
        b.set_execute_with_world(move |ctx, world, res| {
            draw_ui_layer_blur(ctx, world, res, &source, &pass_plans, index, axis);
        });
    });
}

/// Draw what one isolated layer holds, into the surface it was given.
fn draw_ui_layer(
    ctx: &mut acacia_render::context::RenderPassContext<'_>,
    world: &World,
    res: &acacia_render::context::RenderResources<'_>,
    target: &'static str,
    plans: &[UiLayerPlan],
    index: usize,
) {
    let Some(plan) = plans.get(index) else {
        return;
    };
    let Some(pipeline_res) = world.get_resource::<UiPipelineRes>() else {
        return;
    };
    let Some(draw_list) = world.get_resource::<UiDrawList>() else {
        return;
    };
    let Some(gpu_buffers) = world.get_resource::<UiGpuBuffers>() else {
        return;
    };

    let base = plan.view_matrix();
    let [x, y, width, height] = plan.surface_rect();
    let steps = ui_layer_steps(&draw_list.layers, plans, plan.layer);
    let batches = draw_list.layers.batches(plan.layer);
    let pass = ctx.pass();

    // The attachment arrives cleared to the graph's clear colour, or holding
    // whatever the pool last left in it. Neither is the transparent black a
    // layer has to accumulate onto, so the layer writes that itself.
    pass.set_scissor_rect(x, y, width, height);
    pass.set_pipeline(&pipeline_res.stencil.layer_clear);
    pass.draw(0..6, 0..1);

    gpu_buffers.record_view_matrix_at(pass, plan.view_base, &base);
    record_transform_views(
        pass,
        &gpu_buffers,
        &draw_list.batches[batches],
        plan.view_base,
        &base,
    );

    for step in steps {
        match step {
            UiLayerStep::Batches(range) => render_ui_batches(
                pass,
                &draw_list.batches[range],
                UiBatchRenderInput {
                    clips: &draw_list.clips,
                    pipeline_res: &pipeline_res,
                    gpu_buffers: &gpu_buffers,
                    view_base: plan.view_base,
                    depth_test: false,
                    depth_attachment: false,
                    stencil: true,
                    target_rect: None,
                    render_target: Some(plan.surface_rect()),
                    layout_size: [width as f32, height as f32],
                    clip_origin: [plan.bounds[0], plan.bounds[1]],
                },
            ),
            UiLayerStep::Composite(child) => {
                pass.set_scissor_rect(x, y, width, height);
                composite_ui_layer(
                    pass,
                    res,
                    &pipeline_res,
                    &gpu_buffers,
                    target,
                    plans,
                    child,
                    &base,
                    CompositeTarget::Stencil,
                );
            }
        }
    }
}

/// Blur one layer's surface along one axis, into the surface that follows it.
fn draw_ui_layer_blur(
    ctx: &mut acacia_render::context::RenderPassContext<'_>,
    world: &World,
    res: &acacia_render::context::RenderResources<'_>,
    source: &str,
    plans: &[UiLayerPlan],
    index: usize,
    axis: UiBlurAxis,
) {
    let Some(plan) = plans.get(index) else {
        return;
    };
    let Some(pipeline_res) = world.get_resource::<UiPipelineRes>() else {
        return;
    };
    let Some(gpu_buffers) = world.get_resource::<UiGpuBuffers>() else {
        return;
    };
    let Some(view) = graph_texture_view(res, source) else {
        return;
    };
    let slot = index * UNIFORMS_PER_LAYER
        + match axis {
            UiBlurAxis::Across => 1,
            UiBlurAxis::Down => 2,
        };
    let uniform = UiCompositeUniform::blur(plan.content, plan.surface, axis, plan.effect.blur);
    let pass = ctx.pass();
    gpu_buffers.record_composite_at(pass, slot, &uniform);
    let Some(bind_group) =
        gpu_buffers.composite_bind_group(res.gpu, &pipeline_res, slot, view, None)
    else {
        return;
    };
    pass.set_pipeline(&pipeline_res.blur_pipeline);
    pass.set_bind_group(0, &bind_group, &[]);
    pass.draw(0..6, 0..1);
}

/// Put one layer's surface back into whatever composites it, with the effect it
/// was isolated for applied on the way.
///
/// `base` is that parent's own view matrix, so the same call serves a layer
/// landing on a canvas and a layer landing in another layer's surface.
#[derive(Clone, Copy)]
pub(super) enum CompositeTarget {
    Stencil,
    Depth { test: bool },
}

pub(super) fn composite_ui_layer(
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    res: &acacia_render::context::RenderResources<'_>,
    pipeline_res: &UiPipelineRes,
    gpu_buffers: &UiGpuBuffers,
    target: &str,
    plans: &[UiLayerPlan],
    child: UiLayerId,
    base: &[f32; 16],
    attachment: CompositeTarget,
) {
    let Some((slot, plan)) = ui_layer_plan(plans, child) else {
        return;
    };
    let Some(view) = graph_texture_view(res, &ui_layer_result_name(target, plan)) else {
        return;
    };
    let mask = plan
        .effect
        .mask
        .as_ref()
        .and_then(|(source, _)| gpu_buffers.image_source_view(source));
    let slot = slot * UNIFORMS_PER_LAYER;
    let mut uniform =
        UiCompositeUniform::new(*base, plan.bounds, plan.content, plan.surface, &plan.effect);
    // A mask whose pixels have not arrived leaves the layer as it is, rather
    // than hiding what it covers until they do.
    if mask.is_none() {
        uniform.params[1] = 0.0;
    }
    gpu_buffers.record_composite_at(pass, slot, &uniform);
    let Some(bind_group) =
        gpu_buffers.composite_bind_group(res.gpu, pipeline_res, slot, view, mask)
    else {
        return;
    };
    pass.set_pipeline(match attachment {
        CompositeTarget::Stencil => &pipeline_res.stencil.composite,
        CompositeTarget::Depth { test: true } => &pipeline_res.composite_depth_pipeline,
        CompositeTarget::Depth { test: false } => &pipeline_res.composite_depth_always_pipeline,
    });
    pass.set_bind_group(0, &bind_group, &[]);
    pass.draw(0..6, 0..1);
}

/// The texture the render graph is holding under `name`, if it has one.
fn graph_texture_view<'a>(
    res: &'a acacia_render::context::RenderResources<'_>,
    name: &str,
) -> Option<&'a acacia_gpu::api::TextureView> {
    let resource = *res.resource_names.get(name)?;
    let handle = res.allocations.texture_handle(resource)?;
    res.textures.view(handle).ok()
}
