use std::sync::{Mutex, PoisonError};

use acacia_gpu::api::{Buffer, BufferInitDescriptor, BufferUsages};
use acacia_gpu::{GpuDevice, GpuDeviceId, GpuError};

/// Immutable buffer contents shared by successive graphs. Allocation is
/// deferred until graph execution, so constructing a graph needs no device.
/// Replacing this owner leaves buffers retained by earlier graphs intact.
pub struct PersistentBuffer {
    label: String,
    usage: BufferUsages,
    contents: Vec<u8>,
    allocation: Mutex<Option<(GpuDeviceId, Buffer)>>,
}

impl std::fmt::Debug for PersistentBuffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PersistentBuffer")
            .field("label", &self.label)
            .field("size", &self.contents.len())
            .finish_non_exhaustive()
    }
}

impl PersistentBuffer {
    pub fn new(label: impl Into<String>, usage: BufferUsages, contents: Vec<u8>) -> Self {
        Self {
            label: label.into(),
            usage,
            contents,
            allocation: Mutex::default(),
        }
    }

    pub(crate) fn allocate(&self, gpu: &GpuDevice) -> Result<Buffer, GpuError> {
        let mut allocation = self
            .allocation
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some((_, buffer)) = allocation
            .as_ref()
            .filter(|(device, _)| *device == gpu.id())
        {
            return Ok(buffer.clone());
        }
        let buffer = gpu.create_buffer_init(&BufferInitDescriptor {
            label: Some(&self.label),
            contents: &self.contents,
            usage: self.usage,
        })?;
        *allocation = Some((gpu.id(), buffer.clone()));
        Ok(buffer)
    }
}
