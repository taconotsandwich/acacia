use super::*;

/// The name the render graph knows one layer's surface by.
pub(super) fn ui_layer_surface_name(target: &str, layer: UiLayerId) -> String {
    format!("ui_layer_{target}_{}", layer.index())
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
) {
    for index in (0..plans.len()).rev() {
        let plan = &plans[index];
        let surface = ui_layer_surface_name(target, plan.layer);
        let (width, height) = plan.surface;
        let children: Vec<String> = plans
            .iter()
            .filter(|child| child.parent == plan.layer)
            .map(|child| ui_layer_surface_name(target, child.layer))
            .collect();
        let pass_plans = Arc::clone(plans);
        graph.add_pass(&format!("ui_layer_{target}_{}", plan.layer.index()), |b| {
            for child in children {
                b.read(&child);
            }
            b.write_color_fixed(&surface, format, width, height);
            b.set_execute_with_world(move |ctx, world, res| {
                draw_ui_layer(ctx, world, res, target, &pass_plans, index);
            });
        });
    }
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
    pass.set_pipeline(&pipeline_res.layer_clear_pipeline);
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
                );
            }
        }
    }
}

/// Put one layer's surface back into whatever composites it.
///
/// `base` is that parent's own view matrix, so the same call serves a layer
/// landing on a canvas and a layer landing in another layer's surface.
pub(super) fn composite_ui_layer(
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    res: &acacia_render::context::RenderResources<'_>,
    pipeline_res: &UiPipelineRes,
    gpu_buffers: &UiGpuBuffers,
    target: &str,
    plans: &[UiLayerPlan],
    child: UiLayerId,
    base: &[f32; 16],
) {
    let Some((slot, plan)) = ui_layer_plan(plans, child) else {
        return;
    };
    let name = ui_layer_surface_name(target, child);
    let Some(&resource) = res.resource_names.get(&name) else {
        return;
    };
    let Some(handle) = res.allocations.texture_handle(resource) else {
        return;
    };
    let Ok(view) = res.textures.view(handle) else {
        return;
    };
    let uniform = UiCompositeUniform::new(*base, plan.bounds, plan.content, plan.surface);
    gpu_buffers.record_composite_at(pass, slot, &uniform);
    let Some(bind_group) = gpu_buffers.composite_bind_group(res.gpu, pipeline_res, slot, view)
    else {
        return;
    };
    pass.set_pipeline(&pipeline_res.composite_pipeline);
    pass.set_bind_group(0, &bind_group, &[]);
    pass.draw(0..6, 0..1);
}
