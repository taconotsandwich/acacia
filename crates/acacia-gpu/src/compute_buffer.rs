use acacia_ecs::Resource;

use crate::buffer_store::BufferStore;
use crate::device::GpuDevice;
use crate::handle::Handle;
use crate::slot_map::SlotMap;

/// Buffer type for compute buffers.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComputeBufferType {
    Default = 0,
    IndirectArguments = 1,
    Raw = 2,
}

impl ComputeBufferType {
    /// Try to convert a u8 discriminant to a buffer type variant.
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Default),
            1 => Some(Self::IndirectArguments),
            2 => Some(Self::Raw),
            _ => None,
        }
    }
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
    pub gpu_buffer: Option<crate::BufferHandle>,
    /// True when CPU data has been modified but GPU buffer has not been updated.
    pub dirty: bool,
}

pub type ComputeBufferHandle = Handle<ComputeBufferEntry>;

/// Registry for compute buffers, backed by a generational slot map.
pub struct ComputeBufferRegistry {
    buffers: SlotMap<ComputeBufferEntry>,
}

impl Resource for ComputeBufferRegistry {}

impl ComputeBufferRegistry {
    pub fn new() -> Self {
        Self {
            buffers: SlotMap::new("compute_buffer"),
        }
    }

    /// Create a new compute buffer with `count` elements of `stride` bytes each.
    /// Returns `None` if count or stride is zero.
    pub fn create(
        &mut self,
        count: u32,
        stride: u32,
        buffer_type: ComputeBufferType,
    ) -> Option<ComputeBufferHandle> {
        if count == 0 || stride == 0 {
            return None;
        }
        let size = (count as usize) * (stride as usize);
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

    /// Destroy a compute buffer, returning true if it existed.
    pub fn destroy(&mut self, handle: ComputeBufferHandle) -> bool {
        self.buffers.remove(handle).is_ok()
    }

    /// Destroy a compute buffer and its lazy GPU backing allocation, if any.
    pub fn destroy_with_gpu_buffer(
        &mut self,
        handle: ComputeBufferHandle,
        buffers: &mut BufferStore,
    ) -> bool {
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
    ) -> Option<crate::BufferHandle> {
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

    /// Synchronize GPU buffer contents back into CPU-side storage.
    ///
    /// Returns `Ok(false)` when the buffer has no GPU allocation yet.
    pub fn sync_gpu_to_cpu(
        &mut self,
        handle: ComputeBufferHandle,
        gpu: &GpuDevice,
        buffers: &BufferStore,
    ) -> Result<bool, String> {
        let entry = self
            .buffers
            .get_mut(handle)
            .map_err(|err| err.to_string())?;
        if entry.dirty {
            return Ok(false);
        }
        let Some(gpu_buffer) = entry.gpu_buffer else {
            return Ok(false);
        };
        let source = buffers.get(gpu_buffer).map_err(|err| err.to_string())?;
        let size = entry.data.len() as u64;
        let data = pollster::block_on(gpu.read_buffer(source, 0..size, None))
            .map_err(|error| error.to_string())?;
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

fn compute_buffer_usage(buffer_type: ComputeBufferType) -> crate::BufferUsages {
    let mut usage = crate::BufferUsages::STORAGE
        | crate::BufferUsages::COPY_DST
        | crate::BufferUsages::COPY_SRC;
    if buffer_type == ComputeBufferType::IndirectArguments {
        usage |= crate::BufferUsages::INDIRECT;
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
