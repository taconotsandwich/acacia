use acacia_ecs::Resource;

use std::sync::mpsc;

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
        let copy_size = align_copy_size(size);
        let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("compute_buffer_readback"),
            size: copy_size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("compute_buffer_readback"),
            });
        encoder.copy_buffer_to_buffer(source, 0, &staging, 0, copy_size);
        gpu.submit(encoder.finish());

        let slice = staging.slice(..);
        let (sender, receiver) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        gpu.device()
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("device poll");
        receiver
            .recv()
            .map_err(|err| err.to_string())?
            .map_err(|err| err.to_string())?;

        {
            let mapped = slice.get_mapped_range();
            entry.data.copy_from_slice(&mapped[..size as usize]);
        }
        staging.unmap();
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

fn compute_buffer_usage(buffer_type: ComputeBufferType) -> wgpu::BufferUsages {
    let mut usage =
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC;
    if buffer_type == ComputeBufferType::IndirectArguments {
        usage |= wgpu::BufferUsages::INDIRECT;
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
mod tests {
    use super::*;

    #[test]
    fn create_and_get() {
        let mut reg = ComputeBufferRegistry::new();
        let h = reg.create(4, 4, ComputeBufferType::Default).unwrap();
        let entry = reg.get(h).unwrap();
        assert_eq!(entry.count, 4);
        assert_eq!(entry.stride, 4);
        assert_eq!(entry.data.len(), 16);
    }

    #[test]
    fn create_zero_count_fails() {
        let mut reg = ComputeBufferRegistry::new();
        assert!(reg.create(0, 4, ComputeBufferType::Default).is_none());
    }

    #[test]
    fn create_zero_stride_fails() {
        let mut reg = ComputeBufferRegistry::new();
        assert!(reg.create(4, 0, ComputeBufferType::Default).is_none());
    }

    #[test]
    fn set_data_roundtrip() {
        let mut reg = ComputeBufferRegistry::new();
        let h = reg.create(4, 4, ComputeBufferType::Default).unwrap();
        let data: Vec<u8> = (0..16).collect();
        assert!(reg.set_data(h, &data));
        assert_eq!(reg.get_data(h).unwrap(), &data[..]);
    }

    #[test]
    fn set_data_wrong_length() {
        let mut reg = ComputeBufferRegistry::new();
        let h = reg.create(4, 4, ComputeBufferType::Default).unwrap();
        let data = vec![0u8; 8]; // too short
        assert!(!reg.set_data(h, &data));
    }

    #[test]
    fn set_data_marks_dirty() {
        let mut reg = ComputeBufferRegistry::new();
        let h = reg.create(2, 4, ComputeBufferType::Default).unwrap();
        assert!(!reg.get(h).unwrap().dirty);
        let data = vec![0u8; 8];
        reg.set_data(h, &data);
        assert!(reg.get(h).unwrap().dirty);
    }

    #[test]
    fn sync_gpu_to_cpu_without_gpu_buffer_is_noop() {
        let Some(gpu) = crate::test_helpers::try_init_gpu() else {
            return;
        };
        let mut reg = ComputeBufferRegistry::new();
        let store = BufferStore::new();
        let h = reg.create(2, 4, ComputeBufferType::Default).unwrap();

        assert!(!reg.sync_gpu_to_cpu(h, gpu, &store).unwrap());
    }

    #[test]
    fn sync_gpu_to_cpu_preserves_dirty_cpu_data() {
        let Some(gpu) = crate::test_helpers::try_init_gpu() else {
            return;
        };
        let mut reg = ComputeBufferRegistry::new();
        let mut store = BufferStore::new();
        let h = reg.create(2, 4, ComputeBufferType::Default).unwrap();
        assert!(reg.ensure_gpu_buffer(h, gpu, &mut store).is_some());

        let data = 7u32
            .to_le_bytes()
            .into_iter()
            .chain(8u32.to_le_bytes())
            .collect::<Vec<_>>();
        assert!(reg.set_data(h, &data));
        assert!(!reg.sync_gpu_to_cpu(h, gpu, &store).unwrap());

        assert_eq!(reg.get_data(h).unwrap(), &data[..]);
        assert!(reg.get(h).unwrap().dirty);
    }

    #[test]
    fn sync_gpu_to_cpu_handles_unaligned_size() {
        let Some(gpu) = crate::test_helpers::try_init_gpu() else {
            return;
        };
        let mut reg = ComputeBufferRegistry::new();
        let mut store = BufferStore::new();
        let h = reg.create(3, 1, ComputeBufferType::Raw).unwrap();
        assert!(reg.set_data(h, &[1, 2, 3]));
        assert!(reg.ensure_gpu_buffer(h, gpu, &mut store).is_some());

        assert!(reg.sync_gpu_to_cpu(h, gpu, &store).unwrap());
        assert_eq!(reg.get_data(h).unwrap(), &[1, 2, 3]);
    }

    #[test]
    fn dirty_gpu_upload_handles_unaligned_size() {
        let Some(gpu) = crate::test_helpers::try_init_gpu() else {
            return;
        };
        let mut reg = ComputeBufferRegistry::new();
        let mut store = BufferStore::new();
        let h = reg.create(3, 1, ComputeBufferType::Raw).unwrap();
        assert!(reg.ensure_gpu_buffer(h, gpu, &mut store).is_some());
        assert!(reg.set_data(h, &[4, 5, 6]));

        assert!(reg.ensure_gpu_buffer(h, gpu, &mut store).is_some());
        assert!(!reg.get(h).unwrap().dirty);
        assert!(reg.sync_gpu_to_cpu(h, gpu, &store).unwrap());
        assert_eq!(reg.get_data(h).unwrap(), &[4, 5, 6]);
    }

    #[test]
    fn destroy_invalidates_handle() {
        let mut reg = ComputeBufferRegistry::new();
        let h = reg.create(4, 4, ComputeBufferType::Default).unwrap();
        assert!(reg.destroy(h));
        assert!(reg.get(h).is_none());
    }

    #[test]
    fn stale_handle_after_reuse() {
        let mut reg = ComputeBufferRegistry::new();
        let h1 = reg.create(2, 4, ComputeBufferType::Default).unwrap();
        reg.destroy(h1);
        let h2 = reg.create(8, 4, ComputeBufferType::Raw).unwrap();
        assert!(reg.get(h1).is_none());
        let entry = reg.get(h2).unwrap();
        assert_eq!(entry.count, 8);
        assert_eq!(entry.buffer_type, ComputeBufferType::Raw);
    }

    #[test]
    fn double_destroy_returns_false() {
        let mut reg = ComputeBufferRegistry::new();
        let h = reg.create(4, 4, ComputeBufferType::Default).unwrap();
        assert!(reg.destroy(h));
        assert!(!reg.destroy(h));
    }

    #[test]
    fn buffer_types() {
        let mut reg = ComputeBufferRegistry::new();
        let h1 = reg.create(1, 4, ComputeBufferType::Default).unwrap();
        let h2 = reg
            .create(1, 4, ComputeBufferType::IndirectArguments)
            .unwrap();
        let h3 = reg.create(1, 4, ComputeBufferType::Raw).unwrap();
        assert_eq!(reg.get(h1).unwrap().buffer_type, ComputeBufferType::Default);
        assert_eq!(
            reg.get(h2).unwrap().buffer_type,
            ComputeBufferType::IndirectArguments
        );
        assert_eq!(reg.get(h3).unwrap().buffer_type, ComputeBufferType::Raw);
    }

    #[test]
    fn from_u8_conversion() {
        assert_eq!(
            ComputeBufferType::from_u8(0),
            Some(ComputeBufferType::Default)
        );
        assert_eq!(
            ComputeBufferType::from_u8(1),
            Some(ComputeBufferType::IndirectArguments)
        );
        assert_eq!(ComputeBufferType::from_u8(2), Some(ComputeBufferType::Raw));
        assert_eq!(ComputeBufferType::from_u8(3), None);
    }
}
