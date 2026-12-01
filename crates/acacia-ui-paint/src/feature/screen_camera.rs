use super::*;

/// Screen-space UI rendered into its camera's viewport of the LDR target,
/// depth tested against the scene.
pub struct UiScreenCameraFeature;

impl RenderFeature for UiScreenCameraFeature {
    fn in_capture(&self) -> bool {
        false
    }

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
        UiScreenCameraTargetFeature::default().requires()
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        UiScreenCameraTargetFeature::default().produces()
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        UiScreenCameraTargetFeature::default().build(graph, world);
    }
}

/// Screen-space UI rendered into its camera's viewport of `target`. A target
/// with no scene depth, like a 2D camera's, draws it untested.
pub struct UiScreenCameraTargetFeature {
    target: &'static str,
    depth_attachment: bool,
}

impl UiScreenCameraTargetFeature {
    pub fn new(target: &'static str, depth_attachment: bool) -> Self {
        Self {
            target,
            depth_attachment,
        }
    }
}

impl Default for UiScreenCameraTargetFeature {
    fn default() -> Self {
        Self::new("ldr", true)
    }
}

impl RenderFeature for UiScreenCameraTargetFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::ui_screen_camera"
    }

    fn name(&self) -> &str {
        "UI Screen Camera"
    }

    fn description(&self) -> &str {
        "Screen-space UI rendered into a camera's viewport"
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
        let format = ui_target_format(world, target);

        let plans = Arc::new(ui_frame_layer_plans(world));
        let entries = world
            .get_resource::<UiScreenCameraDrawList>()
            .map(|list| list.entries.clone())
            .unwrap_or_default();
        let Some(draw_list) = world.get_resource::<UiDrawList>() else {
            return;
        };
        let render_window = current_render_window(world);
        for entry in entries
            .into_iter()
            .filter(|entry| entry_targets_render_window(entry, render_window))
        {
            let canvas = entry.id();
            let plans = Arc::clone(&plans);
            add_ui_layer_passes("camera", target, format, graph, &plans, &draw_list.layers, &entry);
            graph.add_pass("ui_screen_camera", |b| {
                for plan in plans
                    .iter()
                    .filter(|plan| plan.parent == UiLayerId::ROOT && plan.canvas == canvas)
                {
                    for surface in layer::ui_layer_reads("camera", plan) {
                        b.read(&surface);
                    }
                }
                b.read(target);
                if depth_attachment {
                    b.read_depth("depth");
                }
                b.write_color(target, format);
                b.set_execute_with_world(move |ctx, world, res| {
                    let Some(pipelines) = world.get_resource::<UiPipelines>() else {
                        return;
                    };
                    let Some(pipeline_res) = pipelines.for_format(format) else {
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
                    let current_camera = world.get_resource::<CurrentRenderCamera>();
                    let render_window = current_render_window(world);
                    let Some(target_size) = render_target_size(res, target) else {
                        return;
                    };
                    let current_view = world.get_resource::<CurrentRenderView>();
                    let authoring_preview = world
                        .get_resource::<UiScreenCameraAuthoringPreview>()
                        .is_some_and(|preview| preview.is_active());
                    render_ui_entries(
                        ctx.pass(),
                        &camera_list.entries,
                        UiEntryRenderInput {
                            draw_list: &draw_list,
                            pipeline_res,
                            gpu_buffers: &gpu_buffers,
                            target_size: Some(target_size),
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
                                UiLayerCompositeInput {
                                    pipeline_res,
                                    gpu_buffers: &gpu_buffers,
                                    clips: &draw_list.clips,
                                    target: "camera",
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
    }
}
