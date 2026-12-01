use super::*;

pub(crate) fn graph(graph: &mut RenderGraph, world: &mut World) -> Result<(), String> {
    if world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<BufferPool>().is_none()
        || world.get_resource::<TexturePool>().is_none()
    {
        return Err("rendering requires TextureStore, BufferStore, BufferPool and TexturePool".to_string());
    }

    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut pool = world.remove_resource::<TexturePool>().unwrap();
    let mut buffer_pool = world.remove_resource::<BufferPool>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let pipelines = world.remove_resource::<PipelineCache>().unwrap_or_default();
    let bind_groups = world.remove_resource::<BindGroupStore>().unwrap_or_default();
    let samplers = world.remove_resource::<SamplerCache>().unwrap_or_default();

    #[cfg(feature = "profiler-gpu")]
    let result = {
        let frame_number = acacia_app::profiler_frame_number(world);
        let config = world.get_resource::<acacia_app::ProfilerConfigRes>();
        let configured = config
            .as_ref()
            .is_some_and(|config| config.0.enabled && config.0.gpu_profiling && frame_number.is_some());
        let enabled = config.is_none() || configured;
        drop(config);
        crate::gpu_profiler::prepare_gpu_profiler(world, &gpu, configured);
        match world.remove_resource::<crate::GpuProfiler>() {
            Some(mut profiler) => {
                match profiler.resolve(&gpu) {
                    Ok(completed) => {
                        if let Some(pending) = world.get_resource_mut::<acacia_app::PendingGpuPassTimings>() {
                            pending.0.extend(completed);
                        }
                    }
                    Err(error) => tracing::warn!("GPU profiling disabled: {error}"),
                }
                let timestamp_frame = if enabled {
                    profiler.begin_frame(frame_number)
                } else {
                    None
                };
                let mut pass_names = Vec::new();
                let result = graph.execute_with_world_profiled(
                    &gpu,
                    &mut pool,
                    &mut buffer_pool,
                    &mut textures,
                    &mut buffers,
                    &pipelines,
                    &bind_groups,
                    &samplers,
                    world,
                    timestamp_frame,
                    Some(&mut pass_names),
                );
                match &result {
                    Ok(submission) => profiler.submitted(*submission, pass_names),
                    Err(_) => profiler.cancel_frame(),
                }
                world.insert_resource(profiler);
                result
            }
            _ => graph.execute_with_world_profiled(
                &gpu,
                &mut pool,
                &mut buffer_pool,
                &mut textures,
                &mut buffers,
                &pipelines,
                &bind_groups,
                &samplers,
                world,
                None,
                None,
            ),
        }
    };
    #[cfg(not(feature = "profiler-gpu"))]
    let result = graph.execute_with_world_profiled(
        &gpu,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &pipelines,
        &bind_groups,
        &samplers,
        world,
        None,
        None,
    );

    #[cfg(feature = "profiler")]
    emit_pipeline_statistics_gauges(&pipelines, world);

    world.insert_resource(gpu);
    world.insert_resource(pool);
    world.insert_resource(buffer_pool);
    world.insert_resource(textures);
    world.insert_resource(buffers);
    world.insert_resource(pipelines);
    world.insert_resource(bind_groups);
    world.insert_resource(samplers);
    result
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "the GPU frame was not submitted".to_string())?;
    Ok(())
}

#[cfg(feature = "profiler")]
fn emit_pipeline_statistics_gauges(pipelines: &PipelineCache, world: &World) {
    let is_detailed = world
        .get_resource::<acacia_app::ProfilerConfigRes>()
        .is_some_and(|config| {
            config.0.enabled && config.0.detail_level == acacia_profiler::ProfilerDetailLevel::Detailed
        });
    if !is_detailed {
        return;
    }
    let stats = pipelines.statistics();
    acacia_profiler::scope::gauge_static("gpu.pso_render_builds", stats.render_builds as f64);
    acacia_profiler::scope::gauge_static("gpu.pso_compute_builds", stats.compute_builds as f64);
    acacia_profiler::scope::gauge_static("gpu.pso_hits", stats.hits as f64);
    acacia_profiler::scope::gauge_static("gpu.pso_draw_misses", stats.draw_misses as f64);
    acacia_profiler::scope::gauge_static("gpu.pso_draw_stall_ns", stats.draw_stall_nanoseconds as f64);
    acacia_profiler::scope::gauge_static("gpu.pso_compile_ns", stats.compile_nanoseconds as f64);
    acacia_profiler::scope::gauge_static("gpu.pso_queued", stats.queued as f64);
    acacia_profiler::scope::gauge_static("gpu.pso_pending_lookups", stats.pending_lookups as f64);
    acacia_profiler::scope::gauge_static("gpu.pso_shader_builds", stats.shader_builds as f64);
    acacia_profiler::scope::gauge_static("gpu.pso_shader_hits", stats.shader_hits as f64);
    acacia_profiler::scope::gauge_static("gpu.pso_live_shader_modules", stats.live_shader_modules as f64);
}

#[cfg(all(test, feature = "profiler"))]
#[path = "../tests/driver/execute.rs"]
mod tests;
