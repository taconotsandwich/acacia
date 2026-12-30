use acacia_ecs::Resource;

use crate::buffer_store::BufferStore;
use crate::device::GpuDevice;
use crate::dropped_handles::{DroppedHandles, FinalizeOutcome, FinalizerRouter, RegisteredDroppedHandles};
use acacia_rhi::{BufferUsages, Handle};

use crate::handle::GpuBufferId;
use crate::readback::GpuReadbackRequest;
use crate::slot_map::SlotMap;

/// The most bytes one compute buffer holds: the largest byte length a C#
/// `ComputeBuffer` can describe, so a script cannot ask for an allocation
/// that aborts the process.
pub const MAX_COMPUTE_BUFFER_BYTES: usize = i32::MAX as usize;

/// Buffer type for compute buffers.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ComputeBufferType {
    Default = 0,
    IndirectArguments = 1,
    Raw = 2,
}

/// A compute buffer entry with CPU-side data and optional GPU backing.
pub struct ComputeBufferEntry {
    /// CPU-side data.
    pub data: Vec<u8>,
    /// Number of elements.
    pub count: u32,
    /// Bytes per element.
    pub stride: u32,
    /// Buffer type.
    pub buffer_type: ComputeBufferType,
    /// GPU-side buffer, created lazily.
    pub gpu_buffer: Option<GpuBufferId>,
    /// True when CPU data has been modified but GPU buffer has not been updated.
    pub dirty: bool,
}

pub type ComputeBufferHandle = Handle<ComputeBufferEntry>;

static FINALIZERS: FinalizerRouter<ComputeBufferEntry> = FinalizerRouter::new();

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
    pub fn create(&mut self, count: u32, stride: u32, buffer_type: ComputeBufferType) -> Option<ComputeBufferHandle> {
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
            buffer_type,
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
        let usage = compute_buffer_usage(entry.buffer_type);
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
                let gpu_buffer = buffers.create_init(gpu, "compute_buffer", &upload, usage);
                entry.gpu_buffer = Some(gpu_buffer);
                entry.dirty = false;
                Some(gpu_buffer)
            }
        }
    }

    /// Request an asynchronous readback of the compute buffer's bytes as its
    /// GPU storage buffer holds them, creating that buffer or uploading the
    /// buffer's pending CPU data first, as [`Self::ensure_gpu_buffer`] does.
    /// `None` when `handle` names no buffer or its GPU buffer cannot be made.
    pub fn request_readback(
        &mut self,
        handle: ComputeBufferHandle,
        gpu: &GpuDevice,
        buffers: &mut BufferStore,
    ) -> Option<GpuReadbackRequest> {
        let gpu_buffer = self.ensure_gpu_buffer(handle, gpu, buffers)?;
        let size = self.buffers.get(handle).ok()?.data.len() as u64;
        let source = buffers.get(gpu_buffer).ok()?;
        Some(GpuReadbackRequest::of_buffer(gpu, source, size))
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

    /// Set the CPU-side data of a compute buffer. The data length must match
    /// `count * stride`. Returns `false` if the handle is invalid or the data
    /// length does not match.
    pub fn set_data(&mut self, handle: ComputeBufferHandle, data: &[u8]) -> bool {
        let entry = match self.buffers.get_mut(handle) {
            Ok(e) => e,
            Err(_) => return false,
        };
        let expected = (entry.count as usize) * (entry.stride as usize);
        if data.len() != expected {
            return false;
        }
        entry.data.copy_from_slice(data);
        entry.dirty = true;
        true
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

fn compute_buffer_usage(buffer_type: ComputeBufferType) -> BufferUsages {
    let mut usage = BufferUsages::STORAGE | BufferUsages::COPY_DST | BufferUsages::COPY_SRC;
    if buffer_type == ComputeBufferType::IndirectArguments {
        usage |= BufferUsages::INDIRECT;
    }
    usage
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
