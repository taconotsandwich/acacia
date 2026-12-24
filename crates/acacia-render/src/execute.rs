use crate::TimestampFrame;
use crate::allocator::ResourceAllocations;
use crate::depth_resolve::DepthResolveGpu;
use crate::error::RenderGraphError;
use crate::graph::RhiRenderGraph;
use acacia_ecs::World;
use acacia_ecs::schedule::ReadyRoute;
use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, GpuDevice, PipelineCache, SamplerCache, TexturePool, TextureStore,
};
use acacia_rhi::SubmissionId;

mod record;

pub(crate) use record::PassJob;
use record::record_pass;

impl RhiRenderGraph {
    /// Compile, allocate resources, execute all live passes, and release resources.
    #[allow(clippy::too_many_arguments)]
    pub fn execute(
        &mut self,
        gpu: &GpuDevice,
        pool: &mut TexturePool,
        buffer_pool: &mut BufferPool,
        textures: &mut TextureStore,
        buffers: &mut BufferStore,
        pipelines: &PipelineCache,
        bind_groups: &BindGroupStore,
        samplers: &SamplerCache,
    ) -> Result<(), RenderGraphError> {
        let world = World::new();
        self.execute_inner(
            gpu,
            pool,
            buffer_pool,
            textures,
            buffers,
            pipelines,
            bind_groups,
            samplers,
            &world,
            None,
            None,
        )
        .map(|_| ())
    }

    /// Compile, allocate resources, execute all live passes with ECS world access,
    /// and release resources.
    ///
    /// The `world` reference is forwarded to each pass callback registered via
    /// `set_execute_with_world` / `set_compute_execute_with_world`, enabling
    /// render and compute passes to query ECS data (visibility, transforms,
    /// draw commands, etc.) at execution time. Plain callbacks registered via
    /// `set_execute` / `set_compute_execute` are also invoked, without world access.
    #[allow(clippy::too_many_arguments)]
    pub fn execute_with_world(
        &mut self,
        gpu: &GpuDevice,
        pool: &mut TexturePool,
        buffer_pool: &mut BufferPool,
        textures: &mut TextureStore,
        buffers: &mut BufferStore,
        pipelines: &PipelineCache,
        bind_groups: &BindGroupStore,
        samplers: &SamplerCache,
        world: &World,
    ) -> Result<(), RenderGraphError> {
        self.execute_inner(
            gpu,
            pool,
            buffer_pool,
            textures,
            buffers,
            pipelines,
            bind_groups,
            samplers,
            world,
            None,
            None,
        )
        .map(|_| ())
    }

    /// Like `execute_with_world`, but additionally records GPU timestamps
    /// around each pass using the provided `TimestampFrame`.
    ///
    /// Pass `None` for `timestamp_pool` to skip profiling. The number of passes
    /// that can be timed is limited by the pool's capacity; excess passes are
    /// silently skipped. When `timed_pass_names` is `Some`, the name of each
    /// timed pass is pushed (in slot order) so the caller can map the resolved
    /// timestamps back to pass labels.
    #[allow(clippy::too_many_arguments)]
    pub fn execute_with_world_profiled(
        &mut self,
        gpu: &GpuDevice,
        pool: &mut TexturePool,
        buffer_pool: &mut BufferPool,
        textures: &mut TextureStore,
        buffers: &mut BufferStore,
        pipelines: &PipelineCache,
        bind_groups: &BindGroupStore,
        samplers: &SamplerCache,
        world: &World,
        timestamp_pool: Option<&TimestampFrame>,
        timed_pass_names: Option<&mut Vec<String>>,
    ) -> Result<Option<SubmissionId>, RenderGraphError> {
        self.execute_inner(
            gpu,
            pool,
            buffer_pool,
            textures,
            buffers,
            pipelines,
            bind_groups,
            samplers,
            world,
            timestamp_pool,
            timed_pass_names,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_inner(
        &mut self,
        gpu: &GpuDevice,
        pool: &mut TexturePool,
        buffer_pool: &mut BufferPool,
        textures: &mut TextureStore,
        buffers: &mut BufferStore,
        pipelines: &PipelineCache,
        bind_groups: &BindGroupStore,
        samplers: &SamplerCache,
        world: &World,
        timestamp_pool: Option<&TimestampFrame>,
        mut timed_pass_names: Option<&mut Vec<String>>,
    ) -> Result<Option<SubmissionId>, RenderGraphError> {
        // Skip rendering entirely if the GPU device has been lost. Attempting to
        // record or submit commands on a lost device produces undefined results.
        if gpu.is_device_lost() {
            return Ok(None);
        }

        // What an earlier run kept and no one took goes back to the pool.
        for (_, texture) in self.kept_textures.drain(..) {
            pool.release(texture);
        }

        #[cfg(feature = "profiler")]
        let stage = acacia_profiler::scope::ScopeGuard::new_static("render.graph.compile");
        // 1. Compile the graph, reusing the structural plan when the rebuilt
        // graph matches the previous frame.
        let compiled = self.compile_cached()?;
        #[cfg(feature = "profiler")]
        drop(stage);
        let depth_resolve = world.get_resource::<DepthResolveGpu>();
        if let (Some(resolve), None) = (compiled.depth_resolves.first(), &depth_resolve) {
            let name = self.resources[resolve.depth.0 as usize].name.clone();
            return Err(RenderGraphError::DepthResolveUnavailable(name));
        }
        let depth_resolve = depth_resolve.as_deref();

        #[cfg(feature = "profiler")]
        let stage = acacia_profiler::scope::ScopeGuard::new_static("render.graph.allocate");
        // 2. Allocate physical resources
        let mut allocations =
            ResourceAllocations::allocate(&compiled, self, pool, buffer_pool, textures, buffers, gpu)?;
        #[cfg(feature = "profiler")]
        drop(stage);

        // 3. Assign profiling slots in stable topological order.
        let timed_pass_count = timestamp_pool
            .map(|pool| pool.pool().capacity().min(compiled.pass_order.len() as u32))
            .unwrap_or(0);
        if let Some(names) = timed_pass_names.as_mut() {
            names.extend(
                compiled
                    .pass_order
                    .iter()
                    .take(timed_pass_count as usize)
                    .map(|pass| self.passes[pass.0 as usize].name.clone()),
            );
        }

        #[cfg(feature = "profiler")]
        let stage = acacia_profiler::scope::ScopeGuard::new_static("render.graph.record");
        // 4. Record pass packets on the engine-owned Rayon pool. A dependent
        // pass starts immediately after its own prerequisites finish, while
        // results remain indexed by stable topological order for submission.
        let mut recording_executor = std::mem::take(&mut self.recording_executor);
        let jobs = compiled.pass_order.iter().copied().enumerate().map(|(index, pass_id)| {
            let depth_resolves = compiled
                .depth_resolves
                .iter()
                .filter(|resolve| resolve.position == index)
                .copied()
                .collect();
            PassJob::take(self, pass_id, depth_resolves)
        });
        recording_executor.prepare(jobs, &compiled.recording_schedule.initial_dependencies);
        recording_executor.execute(
            &compiled.recording_schedule.dependents,
            compiled.recording_schedule.maximum_frontier_width,
            |_| ReadyRoute::Worker,
            |job, _| {
                record_pass(
                    self,
                    job,
                    gpu,
                    textures,
                    buffers,
                    pipelines,
                    bind_groups,
                    samplers,
                    &allocations,
                    depth_resolve,
                    world,
                )
            },
        );
        #[cfg(feature = "profiler")]
        drop(stage);

        #[cfg(feature = "profiler")]
        let stage = acacia_profiler::scope::ScopeGuard::new_static("render.graph.submit");
        // Bracket each timed packet on this thread in stable graph order; worker
        // callbacks stay parallel.
        let packets = recording_executor
            .take_results()
            .enumerate()
            .flat_map(|(index, packet)| {
                match timestamp_pool {
                    Some(frame) => frame.wrap_pass(
                        gpu,
                        index,
                        &self.passes[compiled.pass_order[index].0 as usize].name,
                        packet,
                    ),
                    None => [None, Some(packet), None],
                }
                .into_iter()
                .flatten()
            });
        let submission = gpu.submit_ordered(packets);
        #[cfg(feature = "profiler")]
        drop(stage);
        self.recording_executor = recording_executor;

        #[cfg(feature = "profiler")]
        let stage = acacia_profiler::scope::ScopeGuard::new_static("render.graph.release");
        // 7. Keep what the graph keeps for its view's next frame once it is
        // submitted, and return the other graph-owned resources even when
        // submission reports an error.
        if submission.is_ok() {
            #[cfg(feature = "profiler")]
            acacia_profiler::scope::counter_static("render.graphs", 1);
            let mut kept_textures = Vec::with_capacity(self.kept.len() + self.kept_aliases.len());
            for name in &self.kept {
                if let Some(&id) = self.resource_names.get(name)
                    && let Some(tex) = allocations.take_texture(id, pool)
                {
                    kept_textures.push((name.clone(), tex));
                }
            }
            for (alias, id) in &self.kept_aliases {
                if let Some(tex) = allocations.take_texture(*id, pool) {
                    kept_textures.push((alias.clone(), tex));
                }
            }
            self.kept_textures = kept_textures;
        }
        allocations.release_all(pool, buffer_pool);
        #[cfg(feature = "profiler")]
        drop(stage);

        Ok(Some(submission.map_err(crate::engine::render_graph_error_from_gpu)?))
    }
}

#[cfg(test)]
#[path = "tests/execute/mod.rs"]
mod tests;
