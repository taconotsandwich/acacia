use acacia_ecs::Resource;

use crate::api::{Buffer, CommandEncoderDescriptor};
use crate::handle::GpuBufferId;
use crate::{BufferStore, GpuDevice, GpuError};

struct PendingBufferWrite {
    buffer: Buffer,
    offset: u64,
    data: Vec<u8>,
}

/// Buffer writes collected during frame preparation and submitted together.
///
/// The batch retains each destination buffer until submission, so releasing a
/// store handle after queuing does not drop work already recorded. Explicitly
/// destroying a buffer still invalidates every reference to that GPU object.
#[derive(Default)]
pub struct FrameUploadBatch {
    writes: Vec<PendingBufferWrite>,
}

impl Resource for FrameUploadBatch {}

impl FrameUploadBatch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn write(
        &mut self,
        buffers: &BufferStore,
        handle: GpuBufferId,
        offset: u64,
        data: &[u8],
    ) -> Result<(), GpuError> {
        self.write_buffer(buffers.get(handle)?, offset, data);
        Ok(())
    }

    pub fn write_buffer(&mut self, buffer: &Buffer, offset: u64, data: &[u8]) {
        self.writes.push(PendingBufferWrite {
            buffer: buffer.clone(),
            offset,
            data: data.to_vec(),
        });
    }

    /// The last write overlapping this range, if any, must replace the
    /// whole range with these bytes before its snapshot can be published.
    pub fn pending_write_matches(&self, buffer: &Buffer, offset: u64, data: &[u8]) -> Option<bool> {
        let end = offset.saturating_add(data.len() as u64);
        self.writes.iter().rev().find_map(|write| {
            let write_end = write.offset.saturating_add(write.data.len() as u64);
            (write.buffer.raw() == buffer.raw() && write.offset < end && offset < write_end)
                .then(|| write.offset == offset && write.data.as_slice() == data)
        })
    }

    pub fn pending_write_count(&self) -> usize {
        self.writes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.writes.is_empty()
    }

    pub fn clear(&mut self) {
        self.writes.clear();
    }

    /// Submit all queued writes as one ordered transfer packet.
    ///
    /// Returns `true` when a packet was submitted and `false` for an empty
    /// batch. Queued writes are consumed even if backend validation fails.
    pub fn submit(&mut self, gpu: &GpuDevice) -> Result<bool, GpuError> {
        if self.writes.is_empty() {
            return Ok(false);
        }

        let writes = core::mem::take(&mut self.writes);
        let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("frame buffer uploads"),
        });
        for write in writes {
            encoder.write_buffer_owned(&write.buffer, write.offset, write.data);
        }
        gpu.submit(encoder.finish())?;
        Ok(true)
    }
}

#[cfg(test)]
#[path = "tests/frame_upload_batch/mod.rs"]
mod tests;
