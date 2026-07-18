use super::*;

pub(super) fn prepare_camera_render_job(world: &mut acacia_ecs::World, job: &CameraRenderJob) {
    let _ = upload_camera_uniforms_for_job(world, job);
    rebuild_visibility_for_camera(world, job);
    let _ = collect_draw_lists_for_camera(world, job);
}

pub(super) fn viewport_covers_target(
    viewport: CameraViewportPixels,
    target_width: u32,
    target_height: u32,
) -> bool {
    viewport.x == 0
        && viewport.y == 0
        && viewport.width == target_width.max(1)
        && viewport.height == target_height.max(1)
}

pub(super) fn render_one_camera_output(
    world: &mut acacia_ecs::World,
    graph: &mut acacia_render::graph::RenderGraph,
    frame_target: &acacia_render::frame_target::FrameTarget,
    target_settings: &acacia_render::RenderTargetSettings,
    camera_settings: ActiveCameraSettings,
    current_camera: acacia_render::CurrentRenderCamera,
    current_view: Option<acacia_render::CurrentRenderView>,
) {
    use acacia_gpu::{BufferPool, PipelineCache, SamplerCache, TexturePool};
    use acacia_render::pipeline::RenderPipeline;

    let mut output_texture = frame_target.texture;
    let mut output_width = frame_target.width;
    let mut output_height = frame_target.height;

    if let Some(target_handle) = camera_settings.target_texture {
        let Some(target) = ensure_camera_render_texture_target(world, target_handle) else {
            return;
        };
        output_texture = target.color_texture;
        output_width = target.width;
        output_height = target.height;
    }
    world.insert_resource(current_camera);
    match current_view {
        Some(view) => world.insert_resource(view),
        None => {
            if world
                .get_resource::<acacia_render::CurrentRenderView>()
                .is_some_and(|view| view.space == RenderViewSpace::World3D)
            {
                world.remove_resource::<acacia_render::CurrentRenderView>();
            }
        }
    }

    graph.clear();
    let output = camera_settings.output_for_target(output_width, output_height);
    graph.set_viewport_rect(
        output.viewport.x,
        output.viewport.y,
        output.viewport.width,
        output.viewport.height,
    );
    graph.set_sample_count(target_settings.valid_sample_count());
    let color_clear = if viewport_covers_target(output.viewport, output_width, output_height) {
        output.color_clear
    } else {
        None
    };
    if let Some(color) = color_clear {
        graph.set_clear_color(color);
    } else {
        graph.set_color_load();
    }
    graph.set_depth_clear(output.clear_depth);
    graph.import_texture(frame_target.output_resource(), output_texture);
    world.insert_resource(CurrentRenderCameraOutput {
        clear_mode: camera_settings.clear_mode,
        clears_color: color_clear.is_some(),
        clears_depth: output.clear_depth,
        draws_skybox: output.draws_skybox,
    });

    // Seed the build-time multiview capability flag from the device *before*
    // building the graph. Shadow/lighting features read this to pick the
    // multiview cascade-array path vs the single-atlas fallback; `GpuDevice`
    // is still present here but is removed below before graph execution.
    let multiview_support = world
        .get_resource::<GpuDevice>()
        .map(|gpu| gpu.supports_multiview())
        .unwrap_or(false);
    world.insert_resource(acacia_render::MultiviewSupport(multiview_support));

    let pipeline = world.resource::<RenderPipeline>();
    pipeline.build_graph(graph, world);
    graph.set_output(frame_target.output_resource());

    let has_textures = world.get_resource::<TextureStore>().is_some();
    let has_buffers = world.get_resource::<BufferStore>().is_some();
    let has_buffer_pool = world.get_resource::<BufferPool>().is_some();
    let has_pool = world.get_resource::<TexturePool>().is_some();

    if has_textures && has_buffers && has_buffer_pool && has_pool {
        let gpu = world.remove_resource::<GpuDevice>().unwrap();
        let mut pool = world.remove_resource::<TexturePool>().unwrap();
        let mut buffer_pool = world.remove_resource::<BufferPool>().unwrap();
        let mut textures = world.remove_resource::<TextureStore>().unwrap();
        let mut buffers = world.remove_resource::<BufferStore>().unwrap();
        let pipelines = world.remove_resource::<PipelineCache>().unwrap_or_default();
        let bind_groups = world
            .remove_resource::<BindGroupStore>()
            .unwrap_or_default();
        let samplers = world.remove_resource::<SamplerCache>().unwrap_or_default();

        // With `profiler-gpu`, route through the profiled execute so the render
        // graph stamps each pass with GPU timestamps. The previous frame's
        // timestamps are read back first (1-frame latency) and deposited into
        // PendingGpuPassTimings, which acacia-app's profiler_finalize drains into
        // the next FrameRecord. Assumes a single profiled execute per frame (the
        // editor viewport, the only build that enables this feature, is
        // single-camera); a no-op when no GpuProfiler resource is present.
        #[cfg(feature = "profiler-gpu")]
        let result = {
            if let Some(mut profiler) = world.remove_resource::<acacia_render::GpuProfiler>() {
                let previous = profiler.resolve(&gpu);
                if !previous.is_empty() {
                    if let Some(pending) =
                        world.get_resource_mut::<acacia_app::PendingGpuPassTimings>()
                    {
                        pending.0 = previous;
                    }
                }
                profiler.begin_frame(0);
                let mut pass_names = Vec::new();
                let r = graph.execute_with_world_profiled(
                    &gpu,
                    &mut pool,
                    &mut buffer_pool,
                    &mut textures,
                    &mut buffers,
                    &pipelines,
                    &bind_groups,
                    &samplers,
                    world,
                    Some(profiler.pool()),
                    Some(&mut pass_names),
                );
                profiler.record_passes(pass_names);
                world.insert_resource(profiler);
                r
            } else {
                graph.execute_with_world(
                    &gpu,
                    &mut pool,
                    &mut buffer_pool,
                    &mut textures,
                    &mut buffers,
                    &pipelines,
                    &bind_groups,
                    &samplers,
                    world,
                )
            }
        };
        #[cfg(not(feature = "profiler-gpu"))]
        let result = graph.execute_with_world(
            &gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            world,
        );

        if let Err(e) = result {
            tracing::error!("render graph execution failed: {e}");
        }

        world.insert_resource(gpu);
        world.insert_resource(pool);
        world.insert_resource(buffer_pool);
        world.insert_resource(textures);
        world.insert_resource(buffers);
        world.insert_resource(pipelines);
        world.insert_resource(bind_groups);
        world.insert_resource(samplers);
    }
}
