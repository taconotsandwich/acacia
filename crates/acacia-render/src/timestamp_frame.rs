use acacia_gpu::{
    api::{CommandBuffer, CommandEncoderDescriptor},
    GpuDevice, TimestampQueryPool,
};

/// Timestamp storage and optional live instrumentation for a single frame.
pub struct TimestampFrame {
    pub(crate) pool: TimestampQueryPool,
    #[cfg(feature = "profiler-tracy-gpu")]
    pub(crate) tracy: Option<acacia_profiler::tracy_gpu::TracyGpuFrame>,
}

impl TimestampFrame {
    pub fn new(pool: TimestampQueryPool) -> Self {
        Self {
            pool,
            #[cfg(feature = "profiler-tracy-gpu")]
            tracy: None,
        }
    }

    pub fn pool(&self) -> &TimestampQueryPool {
        &self.pool
    }

    /// Called in submission order after parallel pass recording has finished.
    /// Tracy's thread-bound context must observe complete, serial zone pairs.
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
        #[cfg(feature = "profiler-tracy-gpu")]
        let span = self.tracy.as_ref().and_then(|frame| frame.begin(name));

        let mut end = gpu.create_command_encoder(&CommandEncoderDescriptor { label: Some(name) });
        self.pool.write_timestamp(&mut end, slot * 2 + 1);
        #[cfg(feature = "profiler-tracy-gpu")]
        if let (Some(frame), Some(span)) = (self.tracy.as_ref(), span) {
            frame.end(slot, span);
        }

        [Some(begin.finish()), Some(packet), Some(end.finish())]
    }
}
