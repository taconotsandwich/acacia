use super::*;
pub(super) fn source_steps(
    layers: &crate::UILayerTree,
    plans: &[UILayerPlan],
    plan: &UILayerPlan,
    entry: &UICanvasDrawEntry,
    behind: bool,
) -> Vec<UILayerStep> {
    if !behind {
        return ui_layer_steps(layers, plans, plan.layer);
    }
    let steps = if plan.parent == UILayerId::ROOT {
        ui_canvas_steps(
            layers,
            plans,
            entry.batch_start..entry.batch_start + entry.batch_count,
            entry.id(),
        )
    } else {
        ui_layer_steps(layers, plans, plan.parent)
    };
    steps
        .into_iter()
        .take_while(|step| *step != UILayerStep::Composite(plan.layer))
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn capture_root(
    pass: &mut acacia_gpu::api::RenderPass<'_>,
    res: &acacia_render::context::RenderResources<'_>,
    pipeline: &UIPipelineRes,
    buffers: &UIGpuBuffers,
    target_id: acacia_render::VirtualResourceId,
    entry: &UICanvasDrawEntry,
    plan: &UILayerPlan,
    screen_rect_space: ScreenRectSpace,
) {
    let Some(source) = super::layer::graph_texture_view(res, target_id) else {
        return;
    };
    let Some(target_size) = render_target_size(res, target_id) else {
        return;
    };
    let base = super::render::entry_base_view_matrix(entry, Some(target_size), screen_rect_space);
    let mut uniform = UICompositeUniform::new(
        base,
        [
            plan.bounds[0],
            plan.bounds[1],
            plan.surface.0 as f32 / plan.raster_scale[0],
            plan.surface.1 as f32 / plan.raster_scale[1],
        ],
        plan.surface,
        plan.surface,
        &crate::UILayerComposite::default(),
    );
    uniform.uv = [0.0, 0.0, 1.0, 1.0];
    let slot = plan.uniform_base + plan.uniform_count() - 1;
    buffers.record_composite_at(pass, slot, &uniform);
    let Some(group) = buffers.composite_bind_group(res.gpu, pipeline, slot, source, None) else {
        return;
    };
    pass.set_pipeline(&pipeline.stencil.capture);
    pass.set_bind_group(0, &group, &[]);
    pass.draw(0..6, 0..1);
}
