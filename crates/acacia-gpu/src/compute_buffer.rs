use acacia_ecs::Resource;

use crate::buffer_store::BufferStore;
use crate::device::GpuDevice;
use crate::dropped_handles::{DroppedHandles, FinalizeOutcome, FinalizerRouter, RegisteredDroppedHandles};
use acacia_rhi::{BufferUsages, Handle};

use crate::handle::GpuBufferId;
use crate::slot_map::SlotMap;

/// The most bytes one compute buffer holds: the largest byte length a C#
/// `ComputeBuffer` can describe, so a script cannot ask for an allocation
/// that aborts the process.
pub const MAX_COMPUTE_BUFFER_BYTES: usize = i32::MAX as usize;

/// What the GPU may do with a compute buffer. Every one can hold the workgroup
/// counts of an indirect dispatch.
const COMPUTE_BUFFER_USAGE: BufferUsages = BufferUsages::STORAGE
    .union(BufferUsages::INDIRECT)
    .union(BufferUsages::COPY_DST)
    .union(BufferUsages::COPY_SRC);

/// A compute buffer entry with CPU-side data and optional GPU backing.
pub struct ComputeBufferEntry {
    /// CPU-side data.
    pub data: Vec<u8>,
    /// Number of elements.
    pub count: u32,
    /// Bytes per element.
    pub stride: u32,
    /// GPU-side buffer, created lazily.
    pub gpu_buffer: Option<GpuBufferId>,
    /// True when CPU data has been modified but GPU buffer has not been updated.
    pub dirty: bool,
}

pub type ComputeBufferHandle = Handle<ComputeBufferEntry>;

static FINALIZERS: FinalizerRouter<ComputeBufferEntry> = FinalizerRouter::new();

/// Why a compute buffer does not take the data it is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ComputeDataError {
    #[error("invalid compute buffer handle")]
    InvalidBufferHandle,

    #[error("the compute buffer holds {expected} bytes, and the data is {found}")]
    DataLengthMismatch { expected: usize, found: usize },
}

/// Registry for compute buffers, backed by a generational slot map.
pub struct ComputeBufferRegistry {
    buffers: SlotMap<ComputeBufferEntry>,
    dropped: RegisteredDroppedHandles<ComputeBufferEntry>,
}

impl Resource for ComputeBufferRegistry {}

impl ComputeBufferRegistry {
    pub fn new() -> Self {
        let (dropped, first_gen, last_gen) = FINALIZERS.register();
        Self {
            buffers: SlotMap::with_generation_range("compute_buffer", first_gen, last_gen),
            dropped,
        }
    }

    /// Create a new compute buffer with `count` elements of `stride` bytes each.
    /// Returns `None` if count or stride is zero, or if the buffer would hold
    /// more than [`MAX_COMPUTE_BUFFER_BYTES`].
    pub fn create(&mut self, count: u32, stride: u32) -> Option<ComputeBufferHandle> {
        if count == 0 || stride == 0 {
            return None;
        }
        let size = usize::try_from(u64::from(count) * u64::from(stride))
            .ok()
            .filter(|&size| size <= MAX_COMPUTE_BUFFER_BYTES)?;
        let entry = ComputeBufferEntry {
            data: vec![0u8; size],
            count,
            stride,
            gpu_buffer: None,
            dirty: false,
        };
        Some(self.buffers.insert(entry))
    }

    /// The list an owner that cannot reach the registry pushes its buffer's
    /// handle onto as it drops; `GpuComputePlugin` destroys those buffers
    /// after the frame's dispatches.
    pub fn dropped_handles(&self) -> DroppedHandles<ComputeBufferEntry> {
        self.dropped.handles()
    }

    /// Queue `handle` for destruction on the registry that created it, safe to
    /// call from threads with no bound world (such as the CLR finalizer thread).
    pub fn queue_finalized(handle: ComputeBufferHandle) -> FinalizeOutcome {
        FINALIZERS.queue_drop(handle)
    }

    /// Destroy a compute buffer, returning true if it existed.
    pub fn destroy(&mut self, handle: ComputeBufferHandle) -> bool {
        self.buffers.remove(handle).is_ok()
    }

    /// Destroy a compute buffer and its lazy GPU backing allocation, if any.
    pub fn destroy_with_gpu_buffer(&mut self, handle: ComputeBufferHandle, buffers: &mut BufferStore) -> bool {
        let Ok(entry) = self.buffers.remove(handle) else {
            return false;
        };
        if let Some(gpu_buffer) = entry.gpu_buffer {
            let _ = buffers.destroy(gpu_buffer);
        }
        true
    }

    /// Ensure the compute buffer has an up-to-date GPU storage buffer.
    pub fn ensure_gpu_buffer(
        &mut self,
        handle: ComputeBufferHandle,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
    ) -> Option<GpuBufferId> {
        let entry = self.buffers.get_mut(handle).ok()?;
        match entry.gpu_buffer {
            Some(gpu_buffer) => {
                if entry.dirty {
                    let upload = padded_copy_data(&entry.data);
                    buffers.write(gpu, gpu_buffer, 0, &upload).ok()?;
                    entry.dirty = false;
                }
                Some(gpu_buffer)
            }
            None => {
                let upload = padded_copy_data(&entry.data);
                let gpu_buffer = buffers.create_init(gpu, "compute_buffer", &upload, COMPUTE_BUFFER_USAGE);
                entry.gpu_buffer = Some(gpu_buffer);
                entry.dirty = false;
                Some(gpu_buffer)
            }
        }
    }

    /// Synchronize GPU buffer contents back into CPU-side storage.
    ///
    /// Returns `Ok(false)` when the buffer has no GPU allocation yet.
    pub fn sync_gpu_to_cpu(
        &mut self,
        handle: ComputeBufferHandle,
        gpu: &GpuDevice,
        buffers: &BufferStore,
    ) -> Result<bool, crate::GpuError> {
        let entry = self.buffers.get_mut(handle)?;
        if entry.dirty {
            return Ok(false);
        }
        let Some(gpu_buffer) = entry.gpu_buffer else {
            return Ok(false);
        };
        let source = buffers.get(gpu_buffer)?;
        let size = entry.data.len() as u64;
        let data = pollster::block_on(gpu.read_buffer(source, 0..size, None))?;
        entry.data.copy_from_slice(&data);
        entry.dirty = false;
        Ok(true)
    }

    /// Set the CPU-side data of a compute buffer, which must be
    /// `count * stride` bytes.
    pub fn set_data(&mut self, handle: ComputeBufferHandle, data: &[u8]) -> Result<(), ComputeDataError> {
        let entry = self
            .buffers
            .get_mut(handle)
            .map_err(|_| ComputeDataError::InvalidBufferHandle)?;
        let expected = entry.data.len();
        if data.len() != expected {
            return Err(ComputeDataError::DataLengthMismatch {
                expected,
                found: data.len(),
            });
        }
        entry.data.copy_from_slice(data);
        entry.dirty = true;
        Ok(())
    }

    /// Get the CPU-side data of a compute buffer.
    pub fn get_data(&self, handle: ComputeBufferHandle) -> Option<&[u8]> {
        let entry = self.buffers.get(handle).ok()?;
        Some(&entry.data)
    }

    /// Get an immutable reference to a compute buffer entry.
    pub fn get(&self, handle: ComputeBufferHandle) -> Option<&ComputeBufferEntry> {
        self.buffers.get(handle).ok()
    }

    /// Get a mutable reference to a compute buffer entry.
    pub fn get_mut(&mut self, handle: ComputeBufferHandle) -> Option<&mut ComputeBufferEntry> {
        self.buffers.get_mut(handle).ok()
    }
}

impl Default for ComputeBufferRegistry {
    fn default() -> Self {
        Self::new()
    }
}

fn align_copy_size(size: u64) -> u64 {
    (size + 3) & !3
}

fn padded_copy_data(data: &[u8]) -> Vec<u8> {
    let padded_len = align_copy_size(data.len() as u64) as usize;
    if padded_len == data.len() {
        return data.to_vec();
    }
    let mut padded = vec![0; padded_len];
    padded[..data.len()].copy_from_slice(data);
    padded
}

#[cfg(test)]
#[path = "tests/compute_buffer/mod.rs"]
mod tests;
