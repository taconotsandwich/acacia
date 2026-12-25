use super::*;
use crate::resource::VirtualResourceDesc;

pub(crate) fn graph(graph: &mut RhiRenderGraph, world: &mut World) -> Result<(), RenderGraphExecuteError> {
    if world.get_resource::<TextureStore>().is_none()
        || world.get_resource::<BufferStore>().is_none()
        || world.get_resource::<BufferPool>().is_none()
        || world.get_resource::<TexturePool>().is_none()
    {
        return Err(RenderGraphExecuteError::MissingRenderResources);
    }

    let gpu = world.remove_resource::<GpuDevice>().unwrap();
    let mut pool = world.remove_resource::<TexturePool>().unwrap();
    let mut buffer_pool = world.remove_resource::<BufferPool>().unwrap();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let pipelines = world.remove_resource::<PipelineCache>().unwrap_or_default();
    let bind_groups = world.remove_resource::<BindGroupStore>().unwrap_or_default();
    let samplers = world.remove_resource::<SamplerCache>().unwrap_or_default();

    let import_result = resolve_pending_imports(graph, &gpu, &mut textures, &mut buffers, world);
    if let Err(error) = import_result {
        world.insert_resource(gpu);
        world.insert_resource(pool);
        world.insert_resource(buffer_pool);
        world.insert_resource(textures);
        world.insert_resource(buffers);
        world.insert_resource(pipelines);
        world.insert_resource(bind_groups);
        world.insert_resource(samplers);
        return Err(error.into());
    }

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
                        if let Some(mut pending) = world.get_resource_mut::<acacia_app::PendingGpuPassTimings>() {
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
    result?.ok_or(RenderGraphExecuteError::NotSubmitted)?;
    Ok(())
}

fn resolve_pending_imports(
    graph: &mut RhiRenderGraph,
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    buffers: &mut BufferStore,
    world: &mut World,
) -> Result<(), crate::RenderGraphError> {
    let mut pending_textures = Vec::new();
    let mut pending_buffers = Vec::new();
    for (index, resource) in graph.resources.iter().enumerate() {
        match resource.desc {
            VirtualResourceDesc::PendingRenderTexture { handle_bits } => pending_textures.push((index, handle_bits)),
            VirtualResourceDesc::PendingComputeBuffer { handle_bits } => pending_buffers.push((index, handle_bits)),
            _ => {}
        }
    }

    if !pending_textures.is_empty() {
        let Some(mut registry) = world.remove_resource::<RenderTextureRegistry>() else {
            return Err(crate::RenderGraphError::InvalidHandle);
        };
        let mut resolved = Vec::with_capacity(pending_textures.len());
        let mut error = None;
        for (index, handle_bits) in pending_textures {
            let Some(handle) = acacia_rhi::Handle::<RenderTextureEntry>::from_bits(handle_bits) else {
                error = Some(crate::RenderGraphError::InvalidHandle);
                break;
            };
            let Some(target) = registry.ensure_gpu_target(handle, gpu, textures) else {
                error = Some(crate::RenderGraphError::InvalidHandle);
                break;
            };
            resolved.push((index, target.color_texture));
        }
        world.insert_resource(registry);
        if let Some(err) = error {
            return Err(err);
        }
        for (index, handle) in resolved {
            graph.resources[index].desc = VirtualResourceDesc::ImportedTexture { handle };
        }
    }

    if !pending_buffers.is_empty() {
        let Some(bridge) = world
            .get_resource::<crate::render_graph::RenderGraphComputeBridge>()
            .map(|b| b.clone())
        else {
            return Err(crate::RenderGraphError::UnsupportedOperation {
                reason: "compute buffer import requires GpuComputePlugin",
            });
        };
        let mut resolved = Vec::with_capacity(pending_buffers.len());
        for (index, handle_bits) in pending_buffers {
            let Some(handle) = bridge.ensure_gpu_buffer(world, handle_bits, gpu, buffers) else {
                return Err(crate::RenderGraphError::InvalidHandle);
            };
            resolved.push((index, handle));
        }
        for (index, handle) in resolved {
            graph.resources[index].desc = VirtualResourceDesc::ImportedGpuBuffer { handle };
        }
    }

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
