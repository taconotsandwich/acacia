use acacia_ecs::World;
use acacia_gpu::{
    GpuDevice, TimestampQueryPool,
    api::{CommandBuffer, CommandEncoder, CommandEncoderDescriptor},
};
use acacia_rhi::SubmissionId;

/// Timestamp storage for a single frame.
pub struct TimestampFrame {
    pub(crate) pool: TimestampQueryPool,
}

impl TimestampFrame {
    pub fn new(pool: TimestampQueryPool) -> Self {
        Self { pool }
    }

    pub fn pool(&self) -> &TimestampQueryPool {
        &self.pool
    }

    /// Called in submission order after parallel pass recording has finished.
    pub(crate) fn wrap_pass(
        &self,
        gpu: &GpuDevice,
        pass_index: usize,
        name: &str,
        packet: CommandBuffer,
    ) -> [Option<CommandBuffer>; 3] {
        if pass_index >= self.pool.capacity() as usize {
            return [None, Some(packet), None];
        }
        let slot = pass_index as u32;
        let mut begin = gpu.create_command_encoder(&CommandEncoderDescriptor { label: Some(name) });
        self.pool.write_timestamp(&mut begin, slot * 2);

        let mut end = gpu.create_command_encoder(&CommandEncoderDescriptor { label: Some(name) });
        self.pool.write_timestamp(&mut end, slot * 2 + 1);

        [Some(begin.finish()), Some(packet), Some(end.finish())]
    }
}

/// Records begin/end GPU timestamps into a single [`CommandEncoder`] for
/// submissions executed outside the render graph.
pub struct GpuPassRecorder<'a> {
    pool: Option<&'a TimestampQueryPool>,
    labels: Vec<String>,
    open_pass: Option<&'static str>,
}

impl<'a> GpuPassRecorder<'a> {
    #[cfg(feature = "profiler-gpu")]
    pub(crate) fn new(pool: Option<&'a TimestampQueryPool>) -> Self {
        Self {
            pool,
            labels: Vec::new(),
            open_pass: None,
        }
    }

    pub(crate) fn inactive() -> Self {
        Self {
            pool: None,
            labels: Vec::new(),
            open_pass: None,
        }
    }

    /// Mark the start of a named GPU pass inside `encoder`.
    pub fn begin_pass(&mut self, encoder: &mut CommandEncoder, label: &'static str) {
        debug_assert!(self.open_pass.is_none(), "nested GPU pass timing is unsupported");
        let Some(pool) = self.pool else {
            return;
        };
        let slot = self.labels.len() as u32;
        if slot < pool.capacity() {
            pool.write_timestamp(encoder, slot * 2);
            self.open_pass = Some(label);
        }
    }

    /// Mark the end of the currently open GPU pass inside `encoder`.
    pub fn end_pass(&mut self, encoder: &mut CommandEncoder) {
        let Some(label) = self.open_pass.take() else {
            return;
        };
        let Some(pool) = self.pool else {
            return;
        };
        let slot = self.labels.len() as u32;
        pool.write_timestamp(encoder, slot * 2 + 1);
        self.labels.push(label.to_owned());
    }

    #[cfg(feature = "profiler-gpu")]
    pub(crate) fn into_labels(self) -> Vec<String> {
        self.labels
    }
}

/// Profile a GPU submission made outside the render graph, recording pass
/// timestamps into the world's `GpuProfiler` when `profiler-gpu` is enabled.
pub fn profile_gpu_submission<T, E>(
    world: &mut World,
    gpu: &GpuDevice,
    run: impl FnOnce(&mut GpuPassRecorder<'_>) -> Result<(Option<SubmissionId>, T), E>,
) -> Result<T, E> {
    #[cfg(feature = "profiler-gpu")]
    {
        crate::gpu_profiler::profile_gpu_submission(world, gpu, run)
    }
    #[cfg(not(feature = "profiler-gpu"))]
    {
        let _ = (world, gpu);
        let mut recorder = GpuPassRecorder::inactive();
        run(&mut recorder).map(|(_, value)| value)
    }
}
