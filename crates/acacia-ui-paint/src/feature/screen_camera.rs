use super::*;
/// Screen-space UI rendered into its camera's viewport of the LDR target,
/// depth tested against the scene.
pub struct AcaciaUIScreenCameraFeature;

impl AcaciaRenderFeature for AcaciaUIScreenCameraFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::ui_screen_camera"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::UI)
    }

    fn order(&self) -> i32 {
        100
    }

    fn name(&self) -> &str {
        "UI Screen Camera"
    }

    fn description(&self) -> &str {
        "Screen-space UI rendered into a camera's viewport with depth testing"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            acacia_render::engine::run_feature_passes(&AcaciaUIScreenCameraTargetFeature::default(), graph, world);
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaUIScreenCameraFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        AcaciaUIScreenCameraTargetFeature::default().requires()
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        AcaciaUIScreenCameraTargetFeature::default().produces()
    }
}

/// Screen-space UI rendered into its camera's viewport of `target`. A target
/// with no scene depth, like a 2D camera's, draws it untested.
pub struct AcaciaUIScreenCameraTargetFeature {
    target: &'static str,
    depth_attachment: bool,
}

impl AcaciaUIScreenCameraTargetFeature {
    pub fn new(target: &'static str, depth_attachment: bool) -> Self {
        Self {
            target,
            depth_attachment,
        }
    }
}

impl Default for AcaciaUIScreenCameraTargetFeature {
    fn default() -> Self {
        Self::new("ldr", true)
    }
}

impl AcaciaRenderFeature for AcaciaUIScreenCameraTargetFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::ui_screen_camera"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(ui_event(self.target))
    }

    fn order(&self) -> i32 {
        100
    }

    fn name(&self) -> &str {
        "UI Screen Camera"
    }

    fn description(&self) -> &str {
        "Screen-space UI rendered into a camera's viewport"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let target = self.target;
            let depth_attachment = self.depth_attachment;
            let format = ui_target_format(world, target);
            let screen_rect_space = ScreenRectSpace::for_target(target, graph);

            let plans = Arc::new(ui_frame_layer_plans(world));
            let entries = world
                .get_resource::<UIScreenCameraDrawList>()
                .map(|list| list.entries.clone())
                .unwrap_or_default();
            let Some(draw_list) = world.get_resource::<UIDrawList>() else {
                return;
            };
            let render_window = current_render_window(world);
            for entry in entries
                .into_iter()
                .filter(|entry| entry_targets_render_window(entry, render_window))
            {
                let canvas = entry.id();
                let plans = Arc::clone(&plans);
                add_ui_layer_passes(
                    "camera",
                    target,
                    format,
                    screen_rect_space,
                    graph,
                    &plans,
                    &draw_list.layers,
                    &entry,
                );
                graph.add_pass("ui_screen_camera", |b| {
                    let layer_handles = declare_layer_reads(
                        b,
                        "camera",
                        plans
                            .iter()
                            .filter(|plan| plan.parent == UILayerId::ROOT && plan.canvas == canvas),
                    );
                    b.read(target);
                    if depth_attachment {
                        b.read_depth("depth");
                    }
                    let target_id = b.write_color(target, format);
                    b.set_execute_with_world(move |ctx, world, res| {
                        let Some(pipelines) = world.get_resource::<UIPipelines>() else {
                            return;
                        };
                        let Some(pipeline_res) = pipelines.for_format(format) else {
                            return;
                        };
                        let Some(draw_list) = world.get_resource::<UIDrawList>() else {
                            return;
                        };
                        let Some(camera_list) = world.get_resource::<UIScreenCameraDrawList>() else {
                            return;
                        };
                        let Some(gpu_buffers) = world.get_resource::<UIGpuBuffers>() else {
                            return;
                        };
                        if camera_list.entries.is_empty() {
                            return;
                        }
                        let current_camera = world.get_resource::<CurrentRenderCamera>();
                        let render_window = current_render_window(world);
                        let Some(target_size) = render_target_size(res, target_id) else {
                            return;
                        };
                        let current_view = world.get_resource::<CurrentRenderView>();
                        let authoring_preview = world
                            .get_resource::<UIScreenCameraAuthoringPreview>()
                            .is_some_and(|preview| preview.is_active());
                        render_ui_entries(
                            ctx.pass(),
                            &camera_list.entries,
                            UIEntryRenderInput {
                                draw_list: &draw_list,
                                pipeline_res,
                                gpu_buffers: &gpu_buffers,
                                target_size: Some(target_size),
                                screen_rect_space,
                                depth_attachment,
                                stencil: false,
                                plans: &plans,
                            },
                            |entry| {
                                entry.id() == canvas
                                    && entry_targets_render_window(entry, render_window)
                                    && screen_camera_entry_targets_current_camera(
                                        entry,
                                        current_camera.as_deref(),
                                        current_view.as_deref(),
                                        authoring_preview,
                                    )
                            },
                            |entry| entry.depth_test && depth_attachment,
                            |pass, layer, base, test, _, _| {
                                composite_ui_layer(
                                    pass,
                                    res,
                                    layer,
                                    UILayerCompositeInput {
                                        pipeline_res,
                                        gpu_buffers: &gpu_buffers,
                                        clips: &draw_list.clips,
                                        layer_handles: &layer_handles,
                                        plans: &plans,
                                        base,
                                        attachment: CompositeTarget::Depth {
                                            test,
                                            attached: depth_attachment,
                                        },
                                    },
                                );
                            },
                        );
                    });
                });
            }
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaUIScreenCameraTargetFeature {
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
}
