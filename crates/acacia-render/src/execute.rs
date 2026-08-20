use crate::allocator::ResourceAllocations;
use crate::error::RenderGraphError;
use crate::graph::RenderGraph;
use acacia_ecs::World;
use acacia_gpu::{
    api::CommandEncoderDescriptor, BindGroupStore, BufferPool, BufferStore, GpuDevice,
    PipelineCache, SamplerCache, TexturePool, TextureStore, TimestampQueryPool,
};

mod record;
mod schedule;

use record::{record_pass, PassJob};
use schedule::execute_ready;

impl RenderGraph {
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
    }

    /// Like `execute_with_world`, but additionally records GPU timestamps
    /// around each pass using the provided `TimestampQueryPool`.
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
        timestamp_pool: Option<&TimestampQueryPool>,
        timed_pass_names: Option<&mut Vec<String>>,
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
        timestamp_pool: Option<&TimestampQueryPool>,
        mut timed_pass_names: Option<&mut Vec<String>>,
    ) -> Result<(), RenderGraphError> {
        // Skip rendering entirely if the GPU device has been lost. Attempting to
        // record or submit commands on a lost device produces undefined results.
        if gpu.is_device_lost() {
            return Ok(());
        }

        // 1. Compile the graph, reusing the structural plan when the rebuilt
        // graph matches the previous frame.
        let compiled = self.compile_cached()?;

        // 2. Allocate physical resources
        let allocations = ResourceAllocations::allocate(
            &compiled,
            self,
            pool,
            buffer_pool,
            textures,
            buffers,
            gpu,
        )?;

        // 3. Assign profiling slots in stable topological order.
        let timed_pass_count = timestamp_pool
            .map(|pool| pool.capacity().min(compiled.pass_order.len() as u32))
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

        let mut order_index = vec![usize::MAX; self.passes.len()];
        for (index, pass) in compiled.pass_order.iter().enumerate() {
            order_index[pass.0 as usize] = index;
        }

        // 4. Record pass packets on the engine-owned Rayon pool. A dependent
        // pass starts immediately after its own prerequisites finish, while
        // results remain indexed by stable topological order for submission.
        let jobs = compiled
            .pass_order
            .iter()
            .copied()
            .map(|pass_id| {
                PassJob::take(
                    self,
                    pass_id,
                    order_index[pass_id.0 as usize],
                    timed_pass_count,
                )
            })
            .collect::<Vec<_>>();
        let mut command_buffers = execute_ready(
            jobs,
            &compiled.recording_schedule.initial_dependencies,
            &compiled.recording_schedule.dependents,
            |job| {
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
                    world,
                    timestamp_pool,
                )
            },
        );

        // 5. Resolve profiling queries after all pass packets.
        if let Some(timestamp_pool) = timestamp_pool {
            let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
                label: Some("render graph timestamp resolve"),
            });
            timestamp_pool.resolve(&mut encoder, timed_pass_count * 2);
            command_buffers.push(encoder.finish());
        }

        // 6. Preserve stable graph order while submitting all recorded packets once.
        let submission = gpu.submit_ordered(command_buffers);

        // 7. Return graph-owned resources even when submission reports an error.
        allocations.release_all(pool, buffer_pool);

        submission?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/execute/mod.rs"]
mod tests;
