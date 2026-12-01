use crate::api::Buffer;
use crate::{BufferStore, FrameUploadBatch, GpuBufferId, GpuDevice, GpuError};

/// Compute the next power-of-two capacity at least `min_capacity.max(1)` that fits `required`.
pub fn grow_capacity_pow2(current: usize, required: usize, min_capacity: usize) -> usize {
    let mut capacity = current.max(min_capacity).max(1);
    while capacity < required {
        capacity = capacity.saturating_mul(2);
    }
    capacity
}

/// Byte snapshot of the most recent GPU buffer upload so identical payloads skip re-upload.
#[derive(Default)]
pub struct UploadSnapshot {
    bytes: Vec<u8>,
    initialized: bool,
}

impl UploadSnapshot {
    pub fn bytes(&self) -> Option<&[u8]> {
        self.initialized.then_some(self.bytes.as_slice())
    }

    pub fn invalidate(&mut self) {
        self.initialized = false;
        self.bytes.clear();
    }

    pub fn update(&mut self, data: &[u8]) -> bool {
        if self.initialized && self.bytes == data {
            return false;
        }
        self.bytes.clear();
        self.bytes.extend_from_slice(data);
        self.initialized = true;
        true
    }

    /// Queue `data` through `uploads` only when it differs from the previous snapshot.
    pub fn queue_if_changed(
        &mut self,
        uploads: &mut FrameUploadBatch,
        buffers: &BufferStore,
        buffer: GpuBufferId,
        offset: u64,
        data: &[u8],
    ) -> Result<bool, GpuError> {
        if self.initialized && self.bytes == data {
            return Ok(false);
        }
        uploads.write(buffers, buffer, offset, data)?;
        self.update(data);
        Ok(true)
    }

    /// Write `data` directly through `gpu.write_buffer` only when it differs from the previous snapshot.
    pub fn write_if_changed(
        &mut self,
        gpu: &GpuDevice,
        buffer: &Buffer,
        offset: u64,
        data: &[u8],
    ) -> Result<bool, GpuError> {
        if self.initialized && self.bytes == data {
            return Ok(false);
        }
        gpu.write_buffer(buffer, offset, data)?;
        self.update(data);
        Ok(true)
    }
}

#[cfg(test)]
#[path = "tests/upload_snapshot/mod.rs"]
mod tests;
