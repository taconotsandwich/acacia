use super::*;

/// World UI and text share a layer after scene geometry. A pure 2D target
/// carries no scene depth; a 3D target may test against its depth attachment.
pub struct UiWorldSpaceFeature {
    target: &'static str,
    depth_attachment: bool,
}

impl UiWorldSpaceFeature {
    pub fn new(target: &'static str, depth_attachment: bool) -> Self {
        Self {
            target,
            depth_attachment,
        }
    }
}

impl Default for UiWorldSpaceFeature {
    fn default() -> Self {
        Self::new("ldr", true)
    }
}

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
        let mut slots = vec![PipelineSlot::Color(self.target.into())];
        if self.depth_attachment {
            slots.push(PipelineSlot::Depth("depth".into()));
        }
        slots
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(self.target.into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let target = self.target;
        let depth_attachment = self.depth_attachment;
        let settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default();
        let ldr_format = if target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
            world
                .get_resource::<acacia_render::FrameTarget>()
                .map(|target| target.format)
                .unwrap_or(settings.ldr_format)
        } else {
            settings.ldr_format
        };

        let plans = Arc::new(ui_frame_layer_plans(world));
        let entries = world
            .get_resource::<UiWorldSpaceDrawList>()
            .map(|list| list.entries.clone())
            .unwrap_or_default();
        let Some(draw_list) = world.get_resource::<UiDrawList>() else {
            return;
        };
        for entry in entries {
            let canvas = entry.entity;
            let plans = Arc::clone(&plans);
            add_ui_layer_passes(
                "world",
                target,
                ldr_format,
                graph,
                &plans,
                &draw_list.layers,
                &entry,
            );
            graph.add_pass("ui_world_space", |b| {
                for plan in plans
                    .iter()
                    .filter(|plan| plan.parent == UiLayerId::ROOT && plan.canvas == canvas)
                {
                    b.read(&layer::ui_layer_result_name("world", plan));
                }
                b.read(target);
                if depth_attachment {
                    b.read_depth("depth");
                }
                b.write_color(target, ldr_format);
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
                    let Some(target_id) = res.resource_names.get(target) else {
                        return;
                    };
                    let Some(target_handle) = res.allocations.attachment_handle(*target_id) else {
                        return;
                    };
                    let Ok(texture) = res.textures.texture(target_handle) else {
                        return;
                    };
                    let mut viewports = HashMap::new();
                    acacia_render::collect_camera_viewports(world, &mut viewports);
                    let viewport = current_view
                        .entity
                        .and_then(|entity| viewports.get(&entity).copied())
                        .unwrap_or_default()
                        .pixel_rect(texture.width(), texture.height());
                    let rect = [viewport.x, viewport.y, viewport.width, viewport.height];
                    let render_window = current_render_window(world);

                    let pass = ctx.pass();
                    pass.set_viewport(
                        viewport.x as f32,
                        viewport.y as f32,
                        viewport.width as f32,
                        viewport.height as f32,
                        0.0,
                        1.0,
                    );
                    for entry in &world_list.entries {
                        if entry.entity != canvas
                            || !entry_targets_render_window(entry, render_window)
                        {
                            continue;
                        }
                        let Some(matrix) = world_canvas_matrix(entry, world, &current_view) else {
                            continue;
                        };
                        if !projected_canvas_is_stable(entry, matrix, &current_view) {
                            continue;
                        };
                        let view_index = entry.view_index as usize;
                        let matrix_cols = matrix.to_cols_array();
                        gpu_buffers.record_view_matrix_at(pass, view_index, &matrix_cols);
                        let start = entry.batch_start.min(draw_list.batches.len());
                        let end = start
                            .saturating_add(entry.batch_count)
                            .min(draw_list.batches.len());
                        record_transform_views(
                            pass,
                            &gpu_buffers,
                            &draw_list.batches[start..end],
                            view_index,
                            &matrix_cols,
                        );
                        for step in
                            ui_canvas_steps(&draw_list.layers, &plans, start..end, entry.entity)
                        {
                            match step {
                                UiLayerStep::Composite(layer) => {
                                    pass.set_scissor_rect(
                                        viewport.x,
                                        viewport.y,
                                        viewport.width,
                                        viewport.height,
                                    );
                                    composite_ui_layer(
                                        pass,
                                        res,
                                        &pipeline_res,
                                        &gpu_buffers,
                                        &draw_list.clips,
                                        "world",
                                        &plans,
                                        layer,
                                        &matrix_cols,
                                        CompositeTarget::Depth {
                                            test: entry.depth_test,
                                            attached: depth_attachment,
                                        },
                                    );
                                }
                                UiLayerStep::Batches(range) => render_ui_batches(
                                    pass,
                                    &draw_list.batches[range],
                                    UiBatchRenderInput {
                                        clips: &draw_list.clips,
                                        pipeline_res: &pipeline_res,
                                        gpu_buffers: &gpu_buffers,
                                        view_base: view_index,
                                        depth_test: entry.depth_test && depth_attachment,
                                        depth_attachment,
                                        stencil: false,
                                        target_rect: Some([
                                            viewport.x as i32,
                                            viewport.y as i32,
                                            viewport.width as i32,
                                            viewport.height as i32,
                                        ]),
                                        render_target: Some(rect),
                                        layout_size: entry.layout_size,
                                        clip_origin: [0.0, 0.0],
                                        clip_stop: crate::ClipId::ROOT,
                                        clip_scale: [1.0; 2],
                                    },
                                ),
                            }
                        }
                    }
                });
            });
        }
    }
}
