use acacia_ecs::Resource;
use wgpu::util::DeviceExt;

use crate::device::GpuDevice;
use crate::error::GpuError;
use crate::handle::BufferHandle;
use crate::slot_map::SlotMap;

pub struct BufferDescriptor<'a> {
    pub label: &'a str,
    pub size: u64,
    pub usage: wgpu::BufferUsages,
}

pub struct BufferStore {
    slots: SlotMap<wgpu::Buffer>,
}

impl Resource for BufferStore {}

impl BufferStore {
    pub fn new() -> Self {
        Self {
            slots: SlotMap::new("buffer"),
        }
    }

    pub fn create(&mut self, gpu: &GpuDevice, desc: &BufferDescriptor) -> BufferHandle {
        let buffer = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some(desc.label),
            size: desc.size,
            usage: desc.usage,
            mapped_at_creation: false,
        });
        self.slots.insert(buffer)
    }

    pub fn create_init(
        &mut self,
        gpu: &GpuDevice,
        label: &str,
        data: &[u8],
        usage: wgpu::BufferUsages,
    ) -> BufferHandle {
        let buffer = gpu
            .device()
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: data,
                usage,
            });
        self.slots.insert(buffer)
    }

    pub fn write(
        &self,
        gpu: &GpuDevice,
        handle: BufferHandle,
        offset: u64,
        data: &[u8],
    ) -> Result<(), GpuError> {
        let buffer = self.slots.get(handle)?;
        gpu.queue().write_buffer(buffer, offset, data);
        Ok(())
    }

    pub fn get(&self, handle: BufferHandle) -> Result<&wgpu::Buffer, GpuError> {
        self.slots.get(handle)
    }

    pub fn destroy(&mut self, handle: BufferHandle) -> Result<(), GpuError> {
        let buffer = self.slots.remove(handle)?;
        buffer.destroy();
        Ok(())
    }

    /// Drop the slot-map entry for `handle` without calling
    /// `wgpu::Buffer::destroy()` on the underlying buffer. The wgpu buffer
    /// stays alive as long as any bind groups or command buffers reference
    /// it via wgpu's internal reference counting, and is freed automatically
    /// once those references are released.
    ///
    /// Used by the render graph allocator to release per-pass buffers
    /// mid-frame: those buffers must remain valid until the frame's command
    /// encoder is submitted, even though we no longer want to hand them out
    /// via a `BufferHandle` lookup.
    pub fn release_handle(&mut self, handle: BufferHandle) -> Result<(), GpuError> {
        let _ = self.slots.remove(handle)?;
        Ok(())
    }
}

impl Default for BufferStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_helpers::try_init_gpu;

    #[test]
    fn create_buffer() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut store = BufferStore::new();
        let handle = store.create(
            gpu,
            &BufferDescriptor {
                label: "test",
                size: 256,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            },
        );
        assert!(store.get(handle).is_ok());
    }

    #[test]
    fn create_init_and_write() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut store = BufferStore::new();
        let data = [1u8, 2, 3, 4];
        let handle = store.create_init(
            gpu,
            "init",
            &data,
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        );
        assert!(store.write(gpu, handle, 0, &[5, 6, 7, 8]).is_ok());
    }

    #[test]
    fn destroy_and_stale_handle() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut store = BufferStore::new();
        let handle = store.create(
            gpu,
            &BufferDescriptor {
                label: "temp",
                size: 64,
                usage: wgpu::BufferUsages::STORAGE,
            },
        );
        store.destroy(handle).unwrap();
        assert!(store.get(handle).is_err());
    }
}
