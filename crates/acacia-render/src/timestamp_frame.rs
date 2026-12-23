use acacia_gpu::{
    GpuDevice, TimestampQueryPool,
    api::{CommandBuffer, CommandEncoderDescriptor},
};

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
